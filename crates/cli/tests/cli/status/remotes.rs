//! What `status` says of each remote, from what this clone knows alone.

use std::fs;

use register_core::json::Json;

use super::{member, number};
use crate::processes::{Counted, gits};
use crate::sync::{Two, about, list, text};
use crate::{Fixture, git, run_on};

/// The rows about the remotes without the word before them.
fn rows(two: &Two) -> Vec<String> {
    let ran = two.run(&two.a, &["status"]);
    assert_eq!((ran.status, &*ran.err), (0, ""));
    let rows = ran
        .out
        .lines()
        .skip_while(|line| !line.starts_with("remote "));
    let first = rows.clone().next().map(str::to_string);
    let more = rows.skip(1).take_while(|line| line.starts_with("     "));
    first
        .into_iter()
        .chain(more.map(str::to_string))
        .map(|row| row[14..].to_string())
        .collect()
}

/// What the document says about `origin`, as text without the time of the last fetch, and that time.
fn document(two: &Two) -> (String, Option<String>) {
    let ran = two.run(&two.a, &["status", "--json"]);
    assert_eq!((ran.status, &*ran.err), (0, ""));
    let remotes = list(&ran.json(), "remotes");
    let [one] = &remotes[..] else {
        panic!("{}", ran.out);
    };
    let at = one.get("fetchedAt").map(|_| text(one, "fetchedAt"));
    let start = ran.out.find("\"remotes\":[").unwrap() + "\"remotes\":[".len();
    let shown = ran.out[start..].trim_end().strip_suffix("]}").unwrap();
    let shown = match &at {
        Some(at) => shown.replace(&format!("\"fetchedAt\":\"{at}\","), ""),
        None => shown.to_string(),
    };
    (shown, at)
}

/// The members of a remote that has nothing unusual, but for these.
fn plain(level: &str, consent: &str, lacks: u64, is_pushed: bool, more: &str) -> String {
    format!(
        "{{\"remote\":\"origin\",\"level\":\"{level}\",\"consent\":\"{consent}\",\"notThere\":{lacks},\"hasPushWaiting\":{is_pushed},{more}\"purging\":0}}"
    )
}

const AT: &str = "2027-01-15T08:00:00Z";

// REQ-QUERY-009, REQ-SYNC-007: a remote that is only Git's has no row. One that is shared with has one that says what goes there,
// when something came from it last, and what it lacks.
#[test]
fn a_remote_is_told_by_what_is_shared() {
    for git_program in gits() {
        for level in ["ledger", "all"] {
            let two = Two::new(git_program.clone());
            two.a.did("codex:1", "one", 1, "HEAD");
            assert_eq!(rows(&two), [""; 0]);
            assert!(
                two.run(&two.a, &["status", "--json"])
                    .out
                    .contains("\"remotes\":[]")
            );

            two.a.ok(&["share", "origin", level]);
            let what = match level {
                "all" => "ledger and transcripts are shared with it",
                _ => "the ledger is shared with it",
            };
            let expected = [
                format!("origin: {what}; never fetched"),
                "it lacks 2 records of this clone, as of the last sync".to_string(),
            ];
            assert_eq!(rows(&two), expected);
            assert_eq!(document(&two), (plain(level, "stands", 2, false, ""), None));

            two.sync(&two.a, &[], 0);
            let expected = [
                format!("origin: {what}; last fetched {AT}"),
                "it had every record of this clone at the last sync".to_string(),
            ];
            assert_eq!(rows(&two), expected);
            let at = Some(AT.to_string());
            assert_eq!(
                document(&two),
                (plain(level, "stands", 0, false, ""), at.clone())
            );

            // One more link waits, and the remote is not asked.
            let commit = two.a.committed("another");
            two.a.ok(&["link", &commit, "codex:1"]);
            fs::rename(&two.remote, two.a.dir.at("away")).unwrap();
            assert_eq!(
                rows(&two)[1],
                "it lacks 1 record of this clone, as of the last sync"
            );
            assert_eq!(document(&two), (plain(level, "stands", 1, false, ""), at));
        }
    }
}

// REQ-QUERY-009: a remote that is only fetched from.
#[test]
fn a_remote_that_is_fetched_from_shares_nothing() {
    let two = Two::new(gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.b.ok(&["share", "origin", "ledger"]);
    two.b.did("codex:2", "two", 1, "HEAD");
    two.sync(&two.b, &[], 0);
    assert_eq!(two.run(&two.a, &["fetch", "origin"]).status, 0);
    assert_eq!(
        rows(&two),
        [format!(
            "origin: nothing is shared with it; last fetched {AT}"
        )]
    );
    let expected = plain("none", "none", 2, false, "");
    assert_eq!(document(&two), (expected, Some(AT.to_string())));
}

// REQ-QUERY-009, REQ-SYNC-002, REQ-SYNC-007: sharing that is only configured, and a remote whose URL is another one now. In both
// cases nothing goes, and the row says what a person does.
#[test]
fn what_was_not_agreed_to_is_said() {
    let two = Two::new(gits()[0].clone());
    git(&two.a.code, &["config", "register.origin.share", "ledger"]);
    let first = rows(&two);
    assert_eq!(
        first[0],
        "origin: sharing with it waits for you; never fetched"
    );
    assert!(
        first[1].ends_with(
            "so nothing goes there: 'gitregister share origin' shows what would, and agrees to it"
        ),
        "{first:?}"
    );
    let changed = "\"changed\":[\"level\"],";
    let expected = plain("none", "share again", 0, false, "")
        .replace("\"notThere\"", &format!("{changed}\"notThere\""));
    assert_eq!(document(&two).0, expected);

    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    let other = two.a.dir.at("other.git");
    git("/", &["init", "-q", "--bare", &other]);
    git(
        &two.a.code,
        &[
            "remote",
            "set-url",
            "origin",
            &format!("file://user:PLANTED@{other}"),
        ],
    );
    let ran = two.run(&two.a, &["status"]);
    assert!(!ran.out.contains("PLANTED"), "{}", ran.out);
    let rows = rows(&two);
    assert!(
        rows[0].starts_with("origin: sharing with it waits for you; last fetched "),
        "{rows:?}"
    );
    assert!(rows[1].contains("'gitregister share origin'"), "{rows:?}");
    let (shown, _) = document(&two);
    assert!(
        shown.contains("\"consent\":\"share again\",\"changed\":[\"urls\"],"),
        "{shown}"
    );
}

// REQ-QUERY-009, REQ-SYNC-005: a failure that is remembered, with its age and the command that tries again.
#[test]
fn a_remembered_failure_is_told_with_its_age() {
    for (kind, said) in [
        ("refused", "the remote refused a push"),
        ("unsigned", "the ledger commit was not signed"),
        ("invalid", "its ledger is not valid"),
        ("replaced", "its history was replaced"),
        ("missing", "its ledger is gone"),
        ("incomplete", "its ledger did not arrive whole"),
    ] {
        let two = Two::sharing("ledger", gits()[0].clone());
        let path = format!("{}/state/remotes/origin/error", two.a.register());
        let written = format!(
            "{{\"at\":1799992000,\"kind\":\"{kind}\",\"t\":\"remote-error\",\"v\":1,\"words\":\"PLANTED\"}}"
        );
        fs::write(&path, written).unwrap();
        let shown = rows(&two);
        let expected =
            format!("{said} 2 hours ago ({kind}): 'gitregister sync origin' tries again");
        assert_eq!(shown[2], expected);
        let error = format!("\"error\":{{\"kind\":\"{kind}\",\"at\":\"2027-01-15T05:46:40Z\"}},");
        assert_eq!(
            document(&two).0,
            plain("ledger", "stands", 0, false, &error)
        );

        fs::write(&path, "x").unwrap();
        let expected = "what is remembered of the last sync cannot be read and counts as a refusal: 'gitregister sync origin' tries again";
        assert_eq!(rows(&two)[2], expected);
        let error = "\"error\":{\"kind\":\"refused\",\"at\":null},";
        assert_eq!(document(&two).0, plain("ledger", "stands", 0, false, error));
    }
}

// REQ-QUERY-009, REQ-SYNC-008: a push that no sync has followed.
#[test]
fn a_push_that_waits_is_told_with_its_command() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let marker = "{\"at\":1800000000,\"remote\":\"origin\",\"t\":\"pushed\",\"v\":1}";
    two.a.queue_bytes(&super::event(1), marker.as_bytes());
    assert_eq!(
        rows(&two)[2],
        "a push waits for a sync, and may still be under way: 'gitregister sync origin' follows it"
    );
    assert_eq!(document(&two).0, plain("ledger", "stands", 0, true, ""));
    // It is one of the events, and none of a session, a commit or a rewrite.
    let json = two.run(&two.a, &["status", "--json"]).json();
    let numbers = ["events", "sessionEvents", "commitEvents", "rewriteEvents"];
    let numbers = numbers.map(|name| number(&json, &format!("waiting.{name}")));
    assert_eq!(numbers, [1, 0, 0, 0]);
}

// REQ-QUERY-009, REQ-PRIV-002: deletions that a remote did not take.
#[test]
fn a_purge_that_is_not_finished_is_told() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    fs::rename(&two.remote, two.a.dir.at("away")).unwrap();
    assert_eq!(two.run(&two.a, &["purge", "codex:1"]).status, 2);
    let last = rows(&two).pop().unwrap();
    assert_eq!(
        last,
        "1 deletion not finished there: 'gitregister sync origin' tries again"
    );
    let json = two.run(&two.a, &["status", "--json"]).json();
    assert_eq!(number(&list(&json, "remotes")[0], "purging"), 1);
}

// REQ-QUERY-009, REQ-NFR-005: no process with a URL, so no remote is asked, and as many processes of Git however much was recorded.
#[test]
fn status_asks_no_remote() {
    for git_program in gits() {
        let two = Two::sharing("ledger", git_program.clone());
        let counted = Counted::new(&two.a, &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        let first = counted.run(&["status"]);
        for number in 2..6 {
            two.a.did(&format!("codex:{number}"), "more", 1, "HEAD");
        }
        let second = counted.run(&["status"]);
        assert_eq!(first.len(), second.len(), "{first:?} {second:?}");
        assert!(second.len() < 16, "{second:?}");
        for line in &second {
            let words = ["ls-remote", "fetch", "fetch-pack", "push", "send-pack"];
            let is_one = |word: &str| words.contains(&word);
            assert!(
                !line.split(' ').any(is_one) && !line.contains(&two.remote),
                "{line}"
            );
        }
    }
}

// REQ-QUERY-009, REQ-NFR-006: several remotes are told in the order of their names, also one that has only a directory here.
#[test]
fn remotes_are_told_in_the_order_of_their_names() {
    let fixture = Fixture::with_store("sha1");
    for name in ["zoo", "a.b", "origin"] {
        let place = fixture.dir.at(name);
        git("/", &["init", "-q", "--bare", &place]);
        git(&fixture.code, &["remote", "add", name, &place]);
    }
    fixture.ok(&["share", "zoo", "ledger"]);
    git(&fixture.code, &["config", "register.a.b.fetch", "true"]);
    fs::create_dir_all(format!("{}/state/remotes/gone", fixture.register())).unwrap();
    let ran = run_on(&["status", "--json"], crate::real(&fixture.code));
    let names: Vec<String> = list(&ran.json(), "remotes")
        .iter()
        .map(|one| text(one, "remote"))
        .collect();
    assert_eq!(names, ["a.b", "gone", "zoo"]);
    assert_eq!(
        member(&ran.json(), "purgingHere"),
        &Json::Number("0".into())
    );
    let _ = about;
}
