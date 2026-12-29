//! Redacting a session again, here and on the remotes that have seen it (REQ-PRIV-003).

mod remotes;
mod steps;

use std::fs;

use register_core::json::Json;
use register_core::record::Scope;
use register_core::sync::Parsed;
use register_core::sync::purge::Purging;

use crate::disturbed::Disturbed;
use crate::processes::gits;
use crate::recorded::{key, transcript};
use crate::sync::{Two, list, number, session_name, text};
use crate::{Fixture, git, run_on};

const KEY: &str = "codex:1";
const SECRET: &str = "newlyprivate";
const CLEAN: &str = "[REDACTED:literal]";
const SCRUB: &[&str] = &["scrub", KEY, "--json"];

fn rule(one: &Fixture) {
    one.configure("register.redact.literal", SECRET);
}

fn note(one: &Fixture) -> Option<Purging> {
    let path = format!(
        "{}/state/purging/{}",
        one.register(),
        key(KEY).id().as_str()
    );
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => panic!("{error}"),
    };
    let Parsed::Known(note) = Purging::parse(&bytes).unwrap() else {
        panic!("a newer version wrote this file");
    };
    Some(note)
}

/// Everything in a pack or loose, including what no ref leads to. Tree objects need not be UTF-8.
fn holds(one: &Fixture, word: &str) -> bool {
    let all = std::process::Command::new("git")
        .args(["cat-file", "--batch-all-objects", "--batch"])
        .envs([crate::support::ceiling()])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .current_dir(one.store())
        .output()
        .unwrap();
    assert!(all.status.success());
    all.stdout
        .windows(word.len())
        .any(|bytes| bytes == word.as_bytes())
}

fn shared() -> Two {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did(KEY, SECRET, 1, "HEAD");
    two.sync(&two.a, &[], 0);
    two.b.ok(&["fetch", "origin"]);
    for one in [&two.a, &two.b] {
        rule(one);
    }
    two
}

#[track_caller]
fn scrub(one: &Fixture, status: u8) -> Json {
    let ran = one.run(SCRUB);
    assert_eq!(ran.status, status, "{ran:?}");
    assert!(!ran.err.contains(SECRET) && !ran.out.contains(SECRET));
    let doc = ran.json();
    assert_eq!(doc.get("error").is_some(), status == 2);
    assert_eq!(text(doc.get("session").unwrap(), "key"), KEY);
    doc
}

// REQ-PRIV-003, REQ-REDACT-001, REQ-REDACT-002, REQ-REDACT-003, REQ-REDACT-004, REQ-LEDGER-001
#[test]
fn a_rule_found_later_replaces_one_capture_and_nothing_twice() {
    for format in ["sha1", "sha256"] {
        let one = Fixture::with_store(format);
        one.did(KEY, &format!("{SECRET} PASSWORD=oldword"), 1, "HEAD");
        let old = one.snapshots(KEY).remove(0);
        let original = fs::read(one.transcript()).unwrap();
        let before = one.refs();
        let first = scrub(&one, 0);
        assert_eq!(text(&list(&first, "snapshots")[0], "result"), "unchanged");
        assert_eq!(one.refs(), before);
        assert!(holds(&one, SECRET));
        rule(&one);
        let done = scrub(&one, 0);
        let changes = list(&done, "snapshots");
        assert_eq!(changes.len(), 1);
        let item = &changes[0];
        assert_eq!(text(item, "snapshot"), old.as_str());
        assert_eq!(text(item, "result"), "changed");
        assert_eq!(text(item, "from"), "source file");
        assert_eq!(number(item, "redactions"), 2);
        assert_eq!(text(&done, "sourceFile"), one.transcript());
        assert_eq!(fs::read(one.transcript()).unwrap(), original);
        let state = one.ledger().session(&key(KEY)).unwrap();
        assert_eq!(state.current().len(), 1);
        let new = &state.current()[0];
        assert_eq!(text(item, "replacedBy"), new.as_str());
        assert_eq!(
            state.entries(new)[0].body().replaces(),
            std::slice::from_ref(&old)
        );
        assert_eq!(state.scrubbed(), &[old]);
        assert!(!holds(&one, SECRET) && !holds(&one, "oldword"));
        assert!(holds(&one, CLEAN));
        assert!(one.ok(&["transcript", KEY]).contains(CLEAN));
        assert!(one.ok(&["show", "HEAD", "--json"]).contains(new.as_str()));
        let once = one.refs();
        let again = scrub(&one, 0);
        assert_eq!(text(&list(&again, "snapshots")[0], "result"), "unchanged");
        assert_eq!(one.refs(), once);
        assert!(note(&one).is_none());
    }
}

// REQ-PRIV-003, REQ-PRIV-004: a rewritten file stands beside the older state. A new capture cannot undo mixed scope.
#[test]
fn a_rewritten_file_does_not_replace_or_reclassify_the_older_capture() {
    let one = Fixture::with_store("sha1");
    one.imported(&transcript(KEY, SECRET, 1));
    let old = one.snapshots(KEY).remove(0);
    one.did(KEY, "a different prompt", 2, "HEAD");
    rule(&one);
    let items = list(&scrub(&one, 0), "snapshots");
    assert_eq!(items.len(), 2);
    for item in items {
        if text(&item, "snapshot") == old.as_str() {
            assert_eq!(text(&item, "from"), "stored transcript");
            assert_eq!(text(&item, "result"), "changed");
        } else {
            assert_eq!(text(&item, "result"), "unchanged");
        }
    }
    assert!(!holds(&one, SECRET));
    assert!(holds(&one, "a different prompt"));
    for minutes in [3, 4] {
        let state = one.ledger().session(&key(KEY)).unwrap();
        assert_eq!(state.current().len(), 2);
        for id in state.current() {
            assert_eq!(state.entries(id)[0].body().scope(), Scope::Mixed);
        }
        one.imported(&one.worked_here(KEY, "a different prompt", minutes));
    }
}

// REQ-PRIV-003, REQ-REDACT-004: a rule can go away. Re-reading the source must never undo an older redaction.
#[test]
fn changing_one_literal_does_not_restore_another() {
    let one = Fixture::with_store("sha1");
    one.configure("register.redact.literal", "oldword");
    one.did(KEY, &format!("oldword and {SECRET}"), 1, "HEAD");
    git(&one.code, &["config", "--unset", "register.redact.literal"]);
    rule(&one);
    let item = &list(&scrub(&one, 0), "snapshots")[0];
    assert_eq!(text(item, "from"), "stored transcript");
    assert_eq!(number(item, "redactions"), 2);
    assert!(!holds(&one, SECRET) && !holds(&one, "oldword"));
}

// REQ-PRIV-003, REQ-STORE-007
#[test]
fn a_dry_run_does_not_touch_the_store_or_ask_for_missing_content() {
    let two = shared();
    for (one, result) in [(&two.a, "changed"), (&two.b, "not here")] {
        let before = one.everything();
        let mut machine = two.machine(one);
        let ran = run_on(&["scrub", KEY, "--dry-run", "--json"], &mut machine);
        assert_eq!(ran.status, 0, "{ran:?}");
        assert_eq!(text(&list(&ran.json(), "snapshots")[0], "result"), result);
        assert_eq!(one.everything(), before);
        assert!(!machine.git.iter().any(|cmd| cmd.contains(" ls-remote ")
            || cmd.contains(" fetch ")
            || cmd.contains(" push ")));
    }
}
