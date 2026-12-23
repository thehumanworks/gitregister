//! `sessions`.

use register_cli::output::print;
use register_cli::sessions::{Asked, run};
use register_host::Limits;
use register_kernel::names::LEDGER_REF;

use crate::import::EXAMPLE;
use crate::machines::watched;
use crate::recorded::{linked, tombstone};
use crate::{Fixture, git, real, run_on};

const KEY: &str = "my-agent:run_42";

/// A store with sessions of two agents, in most states.
fn recorded() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    fixture.record("codex:old", &"A long prompt. ".repeat(20), 1);
    fixture.record("codex:gone", "Not here", 2);
    fixture.record("codex:same", "The same time", 2);
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    fixture.ok(&["link", "HEAD~1", KEY]);
    fixture.ok(&["link", "HEAD~1", "codex:old"]);
    fixture.ok(&["link", "HEAD", "codex:gone"]);
    fixture.ok(&["unlink", "HEAD", "codex:gone"]);
    let head = fixture.id("HEAD");
    fixture.add(vec![
        linked(&head, "codex:linked", &["tool-commit"], None),
        tombstone("codex:purged", None),
    ]);
    fixture.forget("codex:gone");
    fixture
}

fn keys(out: &str) -> Vec<&str> {
    let rows = out.lines().filter(|line| line.contains(':'));
    rows.map(|line| line.split("  ").next().unwrap()).collect()
}

// REQ-QUERY-005, REQ-LINK-003: the whole list, the newest first.
#[test]
fn every_session_has_a_row() {
    let fixture = recorded();
    let title = "A long prompt. A long prompt. A long prompt. A long prompt.…";
    let expected = format!(
        "\
my-agent:run_42  My-Agent m-1  2026-09-29 17:39 UTC  4 steps  2 commits  here            Pick up issue 1.
codex:gone       codex m-1     2026-09-28 12:55 UTC  2 steps  0 commits  not here
codex:same       codex m-1     2026-09-28 12:55 UTC  2 steps  0 commits  here            The same time
codex:old        codex m-1     2026-09-28 12:54 UTC  2 steps  1 commit   here            {title}
codex:linked                                                  1 commit   never captured
codex:purged                                                  0 commits  purged
"
    );
    let out = fixture.ok(&["sessions"]);
    assert!(out == expected, "\n{out}\n{expected}");
}

// REQ-QUERY-005: by agent, by range and by path. A session of a range counts its commits there.
#[test]
fn the_list_is_filtered() {
    let fixture = recorded();
    let all = [
        "codex:gone",
        "codex:same",
        "codex:old",
        "codex:linked",
        "codex:purged",
    ];
    let list = |arguments: &[&str]| fixture.ok(&[&["sessions"][..], arguments].concat());
    assert_eq!(keys(&list(&["--provider", "codex"])), all);
    assert_eq!(
        list(&["--provider", "code"]),
        "No session is recorded that fits.\n"
    );

    let out = list(&["HEAD"]);
    assert_eq!(keys(&out), [KEY, "codex:old", "codex:linked"]);
    assert!(
        out.contains("2 commits in range") && out.contains("1 commit in range "),
        "{out}"
    );
    let out = list(&["HEAD~1..HEAD"]);
    assert_eq!(keys(&out), [KEY, "codex:linked"]);
    assert!(!out.contains("2 commits"), "{out}");
    assert_eq!(
        keys(&list(&["HEAD~1..HEAD", "--provider", "codex"])),
        ["codex:linked"]
    );
    assert_eq!(keys(&list(&["HEAD..HEAD"])), [""; 0]);

    // Both commits change `file`, and one that is new another one.
    git(&fixture.code, &["add", "unknown"]);
    git(&fixture.code, &["commit", "-q", "-m", "three"]);
    fixture.ok(&["link", "HEAD", "codex:same"]);
    assert_eq!(keys(&list(&["--path", "unknown"])), ["codex:same"]);
    assert_eq!(
        keys(&list(&["--path", "file"])),
        [KEY, "codex:old", "codex:linked"]
    );
    assert_eq!(
        keys(&list(&["--path", "file", "--path", "unknown"])).len(),
        4
    );
    assert_eq!(keys(&list(&["HEAD~1", "--path", "unknown"])), [""; 0]);
    // A path is a name and not a pattern, and it is seen from where the program runs.
    assert_eq!(keys(&list(&["--path", "f*"])), [""; 0]);
    let below = format!("{}/sub", fixture.code);
    let run = |path: &str| run_on(&["sessions", "--path", path], real(&below));
    assert_eq!(keys(&run("../unknown").out), ["codex:same"]);
    assert_eq!(keys(&run("unknown").out), [""; 0]);
    let absolute = format!("{}/unknown", fixture.code);
    assert_eq!(keys(&run(&absolute).out), ["codex:same"]);
    let outside = run("../../elsewhere");
    assert_eq!((outside.status, outside.out.as_str()), (2, ""));
    assert!(
        outside.err.contains("inside this repository"),
        "{}",
        outside.err
    );
}

// REQ-QUERY-005: a path in a bare repository is one from its top.
#[test]
fn a_path_in_a_bare_repository() {
    let fixture = Fixture::with_store("sha1");
    let bare = fixture.dir.at("bare.git");
    git(
        fixture.dir.path(),
        &["clone", "-q", "--bare", &fixture.code, &bare],
    );
    let run = |arguments: &[&str]| run_on(arguments, real(&bare));
    assert_eq!(run(&["link", "HEAD", KEY]).status, 0);
    assert_eq!(keys(&run(&["sessions", "--path", "file"]).out), [KEY]);
    assert_eq!(keys(&run(&["sessions", "--path", "other"]).out), [""; 0]);
}

// REQ-QUERY-005: a range with too many commits, and one that is none.
#[test]
fn a_range_has_a_limit() {
    let fixture = Fixture::with_store("sha1");
    fixture.commits("long", 10_001);
    fixture.ok(&["link", "long~5", KEY]);
    assert_eq!(keys(&fixture.ok(&["sessions", "long~1"])), [KEY]);
    assert_eq!(
        fixture.refused(&["sessions", "long"]),
        "gitregister: 'long' has 10,001 commits, and the sessions of at most 10,000 are looked for. Name a shorter range, such as HEAD~100..HEAD.\n"
    );
    for range in ["nope", "HEAD..nope", ""] {
        let err = fixture.refused(&["sessions", range]);
        assert!(
            err.contains(&format!("cannot list the commits of '{range}'")),
            "{err}"
        );
    }
}

// REQ-QUERY-005, REQ-INST-005: Git lists nothing for the name of a file or a directory, and an empty list would say that
// no session worked on it. A range without a commit in it is one.
#[test]
fn what_names_no_commit_is_refused() {
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", KEY]);
    git(&fixture.code, &["tag", "content", "HEAD:file"]);
    for name in [
        "HEAD:file",
        "HEAD^{tree}",
        "content",
        "HEAD..HEAD:file",
        "HEAD..content",
        "^content",
    ] {
        let says = format!(
            "gitregister: '{name}' names no commit of this repository. Look for it with 'git log --all --oneline'.\n"
        );
        assert_eq!(fixture.refused(&["sessions", name]), says);
        assert_eq!(fixture.refused(&["sessions", name, "--path", "file"]), says);
        assert_eq!(fixture.refused(&["show", name]), says);
    }
    for name in ["HEAD..HEAD", "HEAD..HEAD~1", "HEAD~1^@", "^HEAD"] {
        let out = fixture.ok(&["sessions", name]);
        assert_eq!(out, "No session is recorded that fits.\n", "{name}");
    }
    // The check costs nothing when there are commits.
    for (name, is_checked) in [("HEAD", false), ("HEAD~1", false), ("HEAD..HEAD", true)] {
        let mut machine = watched(real(&fixture.code));
        assert_eq!(run_on(&["sessions", name], &mut machine).status, 0);
        let mut calls = machine.calls.iter();
        let found = calls.any(|call| call.contains("--revs-only"));
        assert_eq!(found, is_checked, "{name} {:?}", machine.calls);
    }
}

// REQ-INST-005: nothing is recorded yet, and that is no failure.
#[test]
fn an_empty_register_says_what_to_do() {
    let fixture = Fixture::with_store("sha1");
    let says = "No session is recorded yet. 'gitregister import <file>' records one from its transcript.\n";
    assert_eq!(fixture.ok(&["sessions"]), says);
    let json = fixture.run(&["sessions", "--json"]).json();
    assert_eq!(json.get("sessions").unwrap().as_array(), Some(&[][..]));
    // A ledger without a session is the same.
    fixture.ok(&["link", "HEAD", KEY]);
    git(fixture.store(), &["update-ref", "-d", LEDGER_REF]);
    assert_eq!(fixture.ok(&["sessions"]), says);
}

// REQ-QUERY-005, REQ-NFR-005, ARCHITECTURE section 7.2: a ledger that is too large to be read whole is listed in parts,
// and the list says that no commits are counted.
#[test]
fn a_ledger_over_the_limits_is_listed_without_counts() {
    let fixture = recorded();
    let whole = fixture.ok(&["sessions"]);
    let list = |limits: Limits, provider, as_json| {
        let asked = Asked {
            provider,
            ..Asked::default()
        };
        let mut machine = crate::disturbed::Disturbed::new(&fixture.code);
        let answer = run(&mut &mut machine, &asked, limits, "gitregister");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let status = print(answer, as_json, &mut out, &mut err);
        assert_eq!((status, err.as_slice()), (0, &b""[..]));
        String::from_utf8(out).unwrap()
    };
    assert_eq!(list(Limits::default(), None, false), whole);
    let files = Limits {
        ledger_files: 8,
        ..Limits::default()
    };
    // So little that not even all entries can be read at once.
    let bytes = Limits {
        ledger_bytes: 1_500,
        ..Limits::default()
    };
    for limits in [files, bytes] {
        let out = list(limits, None, false);
        // A session that only a link names is not found without reading the links.
        let expected = [KEY, "codex:gone", "codex:same", "codex:old", "codex:purged"];
        assert_eq!(keys(&out), expected, "{out}");
        assert!(!out.contains(" commit "), "{out}");
        let note = "The register is too large to count the commits of each session here.";
        assert_eq!(out.matches(note).count(), 1, "{out}");
        assert_eq!(keys(&list(limits, Some("my-agent"), false)), [KEY]);
        let json = list(limits, None, true);
        assert!(
            !json.contains("\"commits") && json.contains("codex:old"),
            "{json}"
        );
    }
}
