//! `forge sync` beside a command that has the lock, and `forge comment` beside one that changes the ledger. The end-to-end tests
//! have the rest.

use std::cell::RefCell;
use std::rc::Rc;

use register_core::json::{Json, Limits, parse};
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
            // The pause of the product lasts longer than another test's program can keep the lock, and this one takes no time.
            within.wait_for_lock();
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

pub fn prints(body: &str) -> Output {
    Output {
        status: 0,
        stdout: format!("HTTP/2.0 200 OK\r\n\r\n{body}").into_bytes(),
        stderr: Vec::new(),
    }
}

/// What GitHub says of a request with one commit and these comments.
fn of_request(question: &str, comments: &str) -> Output {
    let commit = "1".repeat(40);
    prints(&match question {
        "user" => r#"{"id":41}"#.to_string(),
        "repos/o/r/pulls/7" => r#"{"number":7,"commits":1}"#.to_string(),
        "repos/o/r/issues/7/comments" | "repos/o/r/issues/comments/8" => r#"{"id":8}"#.to_string(),
        _ if question.starts_with("repos/o/r/pulls/7/commits?") => {
            format!(r#"[{{"sha":"{commit}","commit":{{"message":"x"}}}}]"#)
        }
        _ => {
            let list = "repos/o/r/issues/7/comments?";
            assert!(question.starts_with(list), "{question}");
            comments.to_string()
        }
    })
}

/// A clone with these sessions at the commit of that request, and the comment that it would write.
fn commenting(sessions: &[&str]) -> (Fixture, String) {
    let fixture = Fixture::with_store("sha1");
    let url = "https://github.com/o/r.git";
    git(&fixture.code, &["remote", "add", "origin", url]);
    let commit = "1".repeat(40);
    let links = sessions.iter();
    fixture.add(
        links
            .map(|one| linked(&commit, one, &["tool-commit"], None))
            .collect(),
    );
    let mut machine = Disturbed::new(&fixture.code);
    machine.forge = Some(Box::new(|question| of_request(question, "[]")));
    let ran = run_on(
        &["forge", "comment", "7", "--dry-run", "--json"],
        &mut machine,
    );
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let json = ran.json();
    let body = json.get("body").and_then(Json::as_str).unwrap();
    (fixture, body.to_string())
}

/// A comment of the account that runs the command, as the list has it.
fn in_the_list(id: u64, body: &str) -> String {
    let body = body.replace('\n', "\\n").replace('"', "\\\"");
    format!(r#"{{"id":{id},"user":{{"id":41}},"body":"{body}"}}"#)
}

/// What a run prints that creates a comment, and its last question. The session is marked private when it does, and after that the
/// list is this one.
fn creates_while_it_is_made_private(
    fixture: &Fixture,
    listed: &str,
    more: &[&str],
) -> (String, String) {
    let listed = listed.to_string();
    let last: Rc<RefCell<String>> = Rc::default();
    let mut machine = Disturbed::new(&fixture.code);
    let (seen, code) = (last.clone(), fixture.code.clone());
    let mut is_created = false;
    machine.forge = Some(Box::new(move |question| {
        let answer = of_request(question, if is_created { &listed } else { "[]" });
        if question.ends_with("/7/comments") {
            let ran = run_on(&["private", KEY], real(&code));
            assert_eq!(ran.status, 0, "{}", ran.err);
            is_created = true;
        }
        *seen.borrow_mut() = question.to_string();
        answer
    }));
    let ran = run_on(&[&["forge", "comment", "7"], more].concat(), &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    (ran.out, last.take())
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D91 points 2 and 5: while the run is at work its session is marked private, and
// another clone posts a newer text. The run takes the link off the comment that it has just created, and says that two stay.
#[test]
fn two_stay_after_the_run_created_one() {
    let (fixture, own) = commenting(&[KEY]);
    let (_, newer) = commenting(&["codex:a", "codex:b"]);
    let listed = format!("[{},{}]", in_the_list(8, &own), in_the_list(9, &newer));
    let (out, last) = creates_while_it_is_made_private(&fixture, &listed, &[]);
    assert_eq!(last, "repos/o/r/issues/comments/8");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert!(lines[0].starts_with("Created the comment on pull request 7 of "));
    assert!(lines[1].starts_with(
        "2 comments of its own stay there. Another one has a newer text: it was made from 2 records, and this clone has 0. Run '"
    ));
    assert!(!out.contains("holds back"));
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D91 point 5: the same without the other clone, and a remote has the link. So the
// comment that the run created stays as it is, and the run says what it shows.
#[test]
fn the_comment_that_the_run_created_shows_a_link_of_a_held_session() {
    let (fixture, own) = commenting(&[KEY]);
    let copy = "refs/register/remotes/origin/ledger";
    let args = ["update-ref", copy, "refs/register/ledger"];
    git(fixture.store(), &args);
    let listed = format!("[{}]", in_the_list(8, &own));
    let (out, last) = creates_while_it_is_made_private(&fixture, &listed, &[]);
    assert!(!last.ends_with("/comments/8"), "{last}");
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(
        out.contains("/r, which this run created, was left as it is: it was made from 1 record, "),
        "{out}"
    );
    assert_eq!(
        out.matches("It shows a link or a capture of a session that this clone holds back, ")
            .count(),
        1
    );
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 5: the document says so too, and of no other comment.
#[test]
fn a_comment_that_the_run_created_and_left_is_marked() {
    let copy = "refs/register/remotes/origin/ledger";
    let args = ["update-ref", copy, "refs/register/ledger"];
    let found = |json: &str| {
        let json = parse(json.trim().as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        assert_eq!(json.get("action").and_then(Json::as_str), Some("left"));
        let found = json.get("found").unwrap();
        let id = found.get("id").and_then(Json::as_i64);
        (
            id,
            found.get("isOfThisRun").cloned(),
            json.get("showingHeld").cloned(),
            json.get("createdId").and_then(Json::as_i64),
        )
    };
    let ids = |ids: &[i64]| {
        Some(Json::Array(
            ids.iter().map(|id| Json::Number(id.to_string())).collect(),
        ))
    };
    let (fixture, own) = commenting(&[KEY]);
    git(fixture.store(), &args);
    let listed = format!("[{}]", in_the_list(8, &own));
    let (out, _) = creates_while_it_is_made_private(&fixture, &listed, &["--json"]);
    let marked = Some(Json::Bool(true));
    assert_eq!(found(&out), (Some(8), marked, ids(&[8]), None));
    // The next run finds it, and did not create it.
    let mut machine = Disturbed::new(&fixture.code);
    machine.forge = Some(Box::new(move |question| of_request(question, &listed)));
    let ran = run_on(&["forge", "comment", "7", "--json"], &mut machine);
    assert_eq!(found(&ran.out), (Some(8), None, ids(&[8]), None));

    // Another clone has posted a newer one, which is what the run is about.
    let newer = commenting(&["codex:a", "codex:b"]).1;
    let two = || {
        let (fixture, own) = commenting(&[KEY]);
        git(fixture.store(), &args);
        let listed = format!("[{},{}]", in_the_list(8, &own), in_the_list(9, &newer));
        (fixture, listed)
    };
    let (fixture, listed) = two();
    let (out, _) = creates_while_it_is_made_private(&fixture, &listed, &["--json"]);
    assert_eq!(found(&out), (Some(9), None, ids(&[8]), Some(8)));
    let (fixture, listed) = two();
    let (out, _) = creates_while_it_is_made_private(&fixture, &listed, &[]);
    assert!(!out.contains("which this run created"), "{out}");
    let says = "to take it off; others can show it again. This run created comment 8.\n";
    assert!(out.ends_with(says), "{out}");

    // Two others stay beside the newest: that of the run is named, wherever it stands among them.
    let newest = commenting(&["codex:a", "codex:b", "codex:c"]).1;
    for (own_id, others) in [(8, [9, 10]), (8, [10, 9])] {
        let (fixture, own) = commenting(&[KEY]);
        git(fixture.store(), &args);
        let listed = [
            in_the_list(own_id, &own),
            in_the_list(others[0], &newer),
            in_the_list(others[1], &newest),
        ];
        let listed = format!("[{}]", listed.join(","));
        let (out, _) = creates_while_it_is_made_private(&fixture, &listed, &[]);
        assert!(out.contains("3 comments of its own stay there"), "{out}");
        assert!(out.ends_with(" This run created comment 8.\n"), "{out}");
    }
}

// REQ-FORGE-001, FORMATS section 8: `createdId` is the comment that the run created and that stays, when `found` does not
// describe it, also when another one is replaced or left with a smaller ID.
#[test]
fn the_document_names_the_comment_that_the_run_created() {
    let id = |out: &str, name: &str| {
        let json = parse(out.trim().as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        json.get(name).and_then(Json::as_i64)
    };
    // It is the only one.
    let (fixture, own) = commenting(&[KEY]);
    let one = format!("[{}]", in_the_list(8, &own));
    let (out, _) = creates_while_it_is_made_private(&fixture, &one, &["--json"]);
    assert_eq!((id(&out, "createdId"), id(&out, "found")), (Some(8), None));
    // Another run was faster, and its comment is kept. So this one is deleted, and there is nothing to name.
    let (fixture, own) = commenting(&[KEY]);
    let two = format!("[{},{}]", in_the_list(7, &own), in_the_list(8, &own));
    let mut machine = Disturbed::new(&fixture.code);
    let mut is_created = false;
    machine.forge = Some(Box::new(move |question| {
        if question.ends_with("/comments/8") {
            let stdout = b"HTTP/2.0 204 No Content\r\n\r\n".to_vec();
            return Output {
                stdout,
                ..prints("")
            };
        }
        let answer = of_request(question, if is_created { &two } else { "[]" });
        is_created |= question.ends_with("/7/comments");
        answer
    }));
    let ran = run_on(&["forge", "comment", "7", "--json"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(id(&ran.out, "deleted"), Some(1));
    assert_eq!(id(&ran.out, "createdId"), None);
    // Nothing is created in a dry run.
    let (fixture, _) = commenting(&[KEY]);
    let mut machine = Disturbed::new(&fixture.code);
    machine.forge = Some(Box::new(|question| of_request(question, "[]")));
    let args = ["forge", "comment", "7", "--dry-run", "--json"];
    let ran = run_on(&args, &mut machine);
    assert_eq!(id(&ran.out, "createdId"), None);
}

/// An answer of a forge with this status line and more headers.
fn answers(status: &str, headers: &str, body: &str) -> Output {
    Output {
        stdout: format!("HTTP/2.0 {status}\r\n{headers}\r\n{body}").into_bytes(),
        ..prints("")
    }
}

/// What `forge comment 7` says when it stops. The lists of comments are these one after the other, and the last one stays.
/// Whoever wants to change or delete the comment `refused` may not.
fn stopped(fixture: &Fixture, lists: &[Output], refused: u64) -> String {
    let run = |more: &[&str]| {
        let (lists, mut listed) = (lists.to_vec(), 0);
        let mut machine = Disturbed::new(&fixture.code);
        machine.forge = Some(Box::new(move |question| {
            if question.starts_with("repos/o/r/issues/7/comments?") {
                listed += 1;
                return lists[listed.min(lists.len()) - 1].clone();
            }
            match question.strip_prefix("repos/o/r/issues/comments/") {
                Some(id) if id == refused.to_string() => answers("403 Forbidden", "", "{}"),
                // The first one is replaced, and the others are deleted.
                Some("7") => prints(r#"{"id":7}"#),
                Some(_) => answers("204 No Content", "", ""),
                None => of_request(question, ""),
            }
        }));
        let ran = run_on(&[&["forge", "comment", "7"], more].concat(), &mut machine);
        assert_eq!(ran.status, 2, "{}", ran.out);
        ran
    };
    let text = run(&[]);
    assert_eq!(text.out, "");
    // The document has the same sentence, and nothing else.
    let json = run(&["--json"]).json();
    let said = json.get("error").and_then(Json::as_str).unwrap();
    assert_eq!(text.err, format!("gitregister: {said}\n"));
    assert_eq!(json.as_object().unwrap().len(), 1);
    said.to_string()
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-NFR-006: a run that stops after a write that the forge did says what it did. Nobody looks for a
// comment that he hears nothing of.
#[test]
fn a_run_that_stops_says_what_it_did_before() {
    let older = commenting(&[]).1;
    let (fixture, own) = commenting(&[KEY]);
    let list = |comments: &[(u64, &str)]| {
        let comments = comments.iter().map(|(id, body)| in_the_list(*id, body));
        prints(&format!("[{}]", Vec::from_iter(comments).join(",")))
    };
    let none = list(&[]);
    let fails = answers("502 Bad Gateway", "", "");
    let next = "Link: <https://pages.invalid/next>; rel=\"next\"\r\n";
    let endless = answers("200 OK", next, "[]");
    for (lists, refused, did) in [
        (vec![none.clone(), fails.clone()], 0, "created comment 8"),
        (vec![none.clone(), endless.clone()], 0, "created comment 8"),
        (
            vec![list(&[(7, &older), (9, &own)])],
            9,
            "replaced the text of comment 7",
        ),
        (
            vec![list(&[(7, &older), (9, &own), (10, &own)])],
            10,
            "replaced the text of comment 7 and deleted 1 further comment",
        ),
        (
            vec![list(&[(7, &own), (9, &own), (10, &own), (11, &own)])],
            11,
            "deleted 2 further comments",
        ),
        // Another run was faster, so it deleted its own again.
        (
            vec![none.clone(), list(&[(7, &own), (8, &own), (9, &own)])],
            9,
            "",
        ),
        (vec![fails], 0, ""),
        (vec![endless], 0, ""),
        (vec![list(&[(7, &older)])], 7, ""),
    ] {
        let said = stopped(&fixture, &lists, refused);
        if did.is_empty() {
            assert!(!said.contains("Before that"), "{said}");
            assert!(!said.contains("nothing more"), "{said}");
            continue;
        }
        let end = format!(
            " Before that, this run {did} on pull request 7. The next run finds what is there."
        );
        assert!(said.ends_with(&end), "{said}");
        assert!(!said.contains("nothing was written"), "{said}");
    }
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-NFR-006: the same when something else than the list stops it: the commits or the ledger cannot be
// read again, or a write gets no answer. Of that one nobody knows whether it was done, so it is not among what the run did.
#[test]
fn a_run_says_what_it_did_whatever_stops_it() {
    const NOT_KNOWN: &str = "Whether it was done is not known";
    #[derive(Clone, Copy, PartialEq)]
    enum Fails {
        Commits,
        Ledger,
        /// The write to the comment with this ID.
        Write(u64),
    }
    let older = commenting(&[]).1;
    for (fails, says, did) in [
        (Fails::Commits, "status 502", "created comment 8"),
        (
            Fails::Ledger,
            "Run `gitregister repair`.",
            "created comment 8",
        ),
        (
            Fails::Write(8),
            NOT_KNOWN,
            "created comment 8 and replaced the text of comment 7",
        ),
        (Fails::Write(7), NOT_KNOWN, "created comment 8"),
    ] {
        let (fixture, own) = commenting(&[KEY]);
        // Another run was faster, with an older ledger.
        let listed = [in_the_list(7, &older), in_the_list(8, &own)].join(",");
        let ledger = format!("{}/refs/register/ledger", fixture.store());
        let mut machine = Disturbed::new(&fixture.code);
        let mut is_created = false;
        machine.forge = Some(Box::new(move |question| {
            if question == "repos/o/r/issues/7/comments" {
                is_created = true;
                if fails == Fails::Ledger {
                    std::fs::write(&ledger, format!("{}\n", "1".repeat(40))).unwrap();
                }
            } else if question.starts_with("repos/o/r/pulls/7/commits?")
                && is_created
                && fails == Fails::Commits
            {
                return answers("502 Bad Gateway", "", "");
            }
            let Some(id) = question.strip_prefix("repos/o/r/issues/comments/") else {
                let list = if is_created { &listed } else { "" };
                return of_request(question, &format!("[{list}]"));
            };
            let id: u64 = id.parse().unwrap();
            match id {
                _ if fails == Fails::Write(id) => Output {
                    status: 1,
                    stdout: Vec::new(),
                    stderr: b"a secret".to_vec(),
                },
                7 => prints(r#"{"id":7}"#),
                _ => answers("204 No Content", "", ""),
            }
        }));
        let ran = run_on(&["forge", "comment", "7"], &mut machine);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{did}");
        assert!(
            ran.err.contains(says) && !ran.err.contains("secret"),
            "{}",
            ran.err
        );
        let end = format!(
            " Before that, this run {did} on pull request 7. The next run finds what is there.\n"
        );
        assert!(ran.err.ends_with(&end), "{}", ran.err);
    }
}
