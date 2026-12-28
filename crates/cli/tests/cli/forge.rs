//! `forge sync` beside a command that has the lock. The end-to-end tests have the rest.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use register_core::json::Json;
use register_host::{Host, Output, RealHost};

use crate::disturbed::Disturbed;
use crate::recorded::linked;
use crate::{Fixture, git, real, run_on, take};

const KEY: &str = "my-agent:run_42";
const THEIRS: &str = "codex:theirs";

// REQ-LINEAGE-004, REQ-STORE-007: the lock is taken when the forge has answered everything, and its holder links the commit
// while `forge sync` waits for it. So a look at the ledger that comes after the questions and before the lock misses the link.
#[test]
fn a_commit_that_is_linked_while_the_lock_is_waited_for_is_left_as_it_is() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let url = "https://github.com/o/r.git";
    git(&fixture.code, &["remote", "add", "origin", url]);
    let (original, squash) = (fixture.id("HEAD~1"), fixture.id("HEAD"));
    fixture.add(vec![linked(&original, KEY, &["tool-commit"], None)]);

    let lock = fixture.layout().lock();
    // Who has the lock, from the last question on.
    let holder: Rc<RefCell<Option<RealHost>>> = Rc::default();
    let mut machine = Disturbed::new(&fixture.code);
    machine.contends = true;
    let (theirs, code, path) = (holder.clone(), fixture.code.clone(), lock.clone());
    let commit = squash.clone();
    machine.forge = Some(Box::new(move |question| {
        let request = format!(
            r#"{{"number":7,"merged":true,"merged_at":"2026-12-01T10:00:00Z","merge_commit_sha":"{commit}","commits":1,"head":{{"sha":"{original}"}}}}"#
        );
        let body = if question.starts_with(&format!("repos/o/r/commits/{commit}/pulls?")) {
            r#"[{"number":7}]"#.to_string()
        } else if question == "repos/o/r/pulls/7" {
            request
        } else {
            assert!(
                question.starts_with("repos/o/r/pulls/7/commits?"),
                "{question}"
            );
            let mut other = real(&code);
            take(&mut other, &path);
            let before = theirs.replace(Some(other));
            assert!(before.is_none(), "this was not the last question");
            format!(r#"[{{"sha":"{original}"}}]"#)
        };
        Output {
            status: 0,
            stdout: format!("HTTP/2.0 200 OK\r\n\r\n{body}").into_bytes(),
            stderr: Vec::new(),
        }
    }));
    let (theirs, within, commit) = (holder.clone(), fixture.clone(), squash.clone());
    machine.instead_of_pause = Some(Box::new(move || {
        if let Some(mut other) = theirs.take() {
            within.add(vec![linked(&commit, THEIRS, &["tool-commit"], None)]);
            other.unlock(&lock).unwrap();
        } else {
            // A program that another test is starting has a copy of the open file for a moment, and with it the lock.
            std::thread::sleep(Duration::from_millis(10));
        }
    }));

    let ran = run_on(&["forge", "sync", "HEAD", "--json"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(machine.pauses > 0, "it did not wait for the lock");
    assert!(holder.borrow().is_none());
    let json = ran.json();
    let commits = json.get("commits").and_then(Json::as_array).unwrap();
    assert_eq!(commits.len(), 0, "{}", ran.out);
    assert_eq!(json.get("alreadyLinked").and_then(Json::as_u64), Some(1));
    // The link that was there, and the one of the holder.
    assert_eq!(fixture.ledger().len(), 2);
}
