//! `resolve`: what is asked of Git, what a second writer changes, and what is said when not everything is known. The
//! end-to-end tests have the rest.

use std::cell::Cell;
use std::rc::Rc;

use register_core::json::Json;
use register_host::Output;

use crate::disturbed::Disturbed;
use crate::import::EXAMPLE;
use crate::machines::{With, Writes, printed, watched};
use crate::random::{Rng, check};
use crate::recorded::{key, linked, tombstone};
use crate::{Fixture, Ran, git, real, run_on, write};

const KEY: &str = "my-agent:run_42";
const CODEX: &str = "codex:picked";
const FILES: &str = "diff-tree --stdin --root -r -z";
const PATCHES: &str = "diff-tree --stdin --root -r -p";

/// Commits this content of `f` on a new branch that starts at the first commit, and gives the ID.
fn change(fixture: &Fixture, branch: &str, content: &str, message: &str) -> String {
    let code = &fixture.code;
    git(code, &["checkout", "-q", "-f", "-B", branch, "HEAD~1"]);
    write(&format!("{code}/f"), content.as_bytes());
    git(code, &["add", "f"]);
    git(code, &["commit", "-q", "-m", message]);
    fixture.id("HEAD")
}

/// A commit whose message names a session, and one with the same patch that is linked to another. The first is `HEAD`.
pub fn fixture() -> (Fixture, String, String) {
    let fixture = Fixture::with_store("sha1");
    let original = change(&fixture, "topic", "x\n", "Original");
    let message = format!("Copy\n\nAgent-Session: {CODEX}\n");
    let copy = change(&fixture, "copy", "x\n", &message);
    fixture.add(vec![linked(&original, KEY, &["tool-commit"], None)]);
    (fixture, original, copy)
}

/// A command on the real machine that may write.
fn writing(fixture: &Fixture) -> With<register_host::RealHost> {
    let mut machine = watched(real(&fixture.code));
    machine.writes = Writes::Kept;
    machine
}

/// `<evidence> <session>[: <reason>]` for each item of a list of the first commit.
fn items(ran: &Ran, list: &str) -> Vec<String> {
    let json = ran.json();
    let commit = &json.get("commits").unwrap().as_array().unwrap()[0];
    let items = commit.get(list).unwrap().as_array().unwrap().iter();
    let words = items.map(|item| {
        let text = |json: &Json, name: &str| {
            let member = json.get(name).and_then(Json::as_str);
            member.unwrap_or_default().to_string()
        };
        let session = item.get("session").map(|one| text(one, "key"));
        let words = format!("{} {}", text(item, "evidence"), session.unwrap_or_default());
        match item.get("reason") {
            Some(_) => format!("{words}: {}", text(item, "reason")),
            None => words,
        }
    });
    words.collect()
}

fn is_incomplete(ran: &Ran) -> bool {
    let json = ran.json();
    let commit = &json.get("commits").unwrap().as_array().unwrap()[0];
    commit.get("mayBeIncomplete").unwrap().as_bool().unwrap()
}

/// What `resolve --json` of HEAD gives, with more arguments, when something happens between the first look and the lock.
fn with_another(
    fixture: &Rc<Fixture>,
    more: &[&str],
    other: impl Fn(&Fixture) + 'static,
) -> (Ran, With<register_host::RealHost>) {
    let mut machine = writing(fixture);
    let (theirs, is_done) = (fixture.clone(), Cell::new(false));
    machine.meanwhile = Some(Box::new(move |args| {
        if args.first() == Some(&"patch-id") && !is_done.replace(true) {
            other(&theirs);
        }
    }));
    let arguments = [&["resolve", "HEAD", "--json", "--write"], more].concat();
    let ran = run_on(&arguments, &mut machine);
    let asked = machine
        .calls
        .iter()
        .position(|call| call.contains(" patch-id "));
    let locked = machine
        .calls
        .iter()
        .rposition(|call| call.starts_with("try_lock"));
    assert!(asked.unwrap() < locked.unwrap(), "the lock came first");
    assert_eq!(ran.status, 0, "{}", ran.err);
    (ran, machine)
}

// REQ-LINEAGE-005, REQ-STORE-007, ARCHITECTURE section 5.7: what is written is decided under the lock, on the ledger as it is
// then, and the answer is that decision and not the first look.
#[test]
fn another_writer_between_the_look_and_the_lock() {
    const ALL: [&str; 1] = ["--accept-candidates"];
    // The same command of somebody else.
    let (fixture, ..) = fixture();
    let fixture = Rc::new(fixture);
    let (ran, _) = with_another(&fixture, &ALL, |other| {
        other.ok(&["resolve", "HEAD", "--write", "--accept-candidates"]);
    });
    assert_eq!(items(&ran, "written"), [""; 0]);
    // The commit has the session of the candidate now.
    let expected = [format!("trailer {CODEX}: already recorded")];
    assert_eq!(items(&ran, "leftOut"), expected);
    assert_eq!(fixture.ledger().len(), 3);

    // A person who withdraws the pairs.
    let (fixture, ..) = self::fixture();
    let fixture = Rc::new(fixture);
    let (ran, _) = with_another(&fixture, &ALL, |other| {
        other.ok(&["unlink", "HEAD", KEY]);
        other.ok(&["unlink", "HEAD", CODEX]);
    });
    assert_eq!(items(&ran, "written"), [""; 0]);
    let expected = [
        format!("trailer {CODEX}: withdrawn"),
        format!("patch-id {KEY}: withdrawn"),
    ];
    assert_eq!(items(&ran, "leftOut"), expected);
    assert_eq!(fixture.ledger().len(), 3);

    // Another candidate. Only its patch is made then.
    let (fixture, original, copy) = self::fixture();
    let third = change(&fixture, "third", "x\n", "Third");
    git(&fixture.code, &["checkout", "-q", "copy"]);
    let fixture = Rc::new(fixture);
    let new = third.clone();
    let (ran, machine) = with_another(&fixture, &ALL, move |other| {
        other.add(vec![linked(&new, "codex:new", &["tool-commit"], None)]);
    });
    let mut written = items(&ran, "written");
    written.sort();
    let expected = [
        "patch-id codex:new".to_string(),
        format!("patch-id {KEY}"),
        format!("trailer {CODEX}"),
    ];
    assert_eq!(written, expected);
    assert_eq!(fixture.ledger().len(), 5);
    for command in [FILES, PATCHES] {
        let given = machine.given.iter();
        let given = given.filter(|(call, _)| call.contains(command));
        let mut inputs = Vec::new();
        for (_, input) in given {
            let mut ids: Vec<&str> = input.lines().collect();
            ids.sort_unstable();
            inputs.push(ids);
        }
        let mut both = vec![original.as_str(), &copy];
        both.sort_unstable();
        assert_eq!(inputs, [both, vec![&third]], "{command}");
    }

    // One that was asked for itself, and that is linked only now.
    let (fixture, original, copy) = self::fixture();
    let twin = change(&fixture, "twin", "y\n", "Twin");
    let two = change(&fixture, "two", "y\n", "Two");
    git(&fixture.code, &["checkout", "-q", "copy"]);
    let fixture = Rc::new(fixture);
    let mut machine = writing(&fixture);
    let (theirs, is_done, new) = (fixture.clone(), Cell::new(false), twin.clone());
    machine.meanwhile = Some(Box::new(move |args| {
        if args.first() == Some(&"patch-id") && !is_done.replace(true) {
            theirs.add(vec![linked(&new, "codex:new", &["tool-commit"], None)]);
        }
    }));
    let arguments = ["resolve", &two, &twin, &copy, "--json", "--write", ALL[0]];
    let ran = run_on(&arguments, &mut machine);
    assert_eq!(items(&ran, "written"), ["patch-id codex:new"], "{original}");
}

// REQ-STORE-007: without locks another writer can come between the decision and the write. It is then decided again.
#[test]
fn a_ledger_that_moves_is_decided_on_again() {
    let (fixture, ..) = fixture();
    let fixture = Rc::new(fixture);
    let (other, mut is_first) = (fixture.clone(), true);
    let mut machine = Disturbed::new(&fixture.code);
    machine.without_locks = true;
    machine.meanwhile = Some(Box::new(move || {
        if std::mem::take(&mut is_first) {
            other.ok(&["unlink", "HEAD", CODEX]);
        }
    }));
    let arguments = [
        "resolve",
        "HEAD",
        "--write",
        "--accept-candidates",
        "--json",
    ];
    let ran = run_on(&arguments, &mut machine);
    assert_eq!(items(&ran, "written"), [format!("patch-id {KEY}")]);
    assert_eq!(
        items(&ran, "leftOut"),
        [format!("trailer {CODEX}: withdrawn")]
    );
    assert_eq!(fixture.ledger().len(), 3);
}

// REQ-NFR-005, REQ-LINEAGE-003: a history has as many linked commits as it likes. Git is started as often for three hundred
// as for one, and makes no patch of a commit that changes other files.
#[test]
fn many_commits_are_compared_together() {
    let fixture = Fixture::with_store("sha1");
    let mut stream = String::new();
    for branch in ["one", "two"] {
        stream += &format!("reset refs/heads/{branch}\n");
        for number in 1..=150 {
            let name = if number % 3 == 0 { branch } else { "f" };
            stream += &format!(
                "commit refs/heads/{branch}\ncommitter A <a@example.com> {number} +0000\ndata 3\n{branch}M 644 inline {name}\ndata {}\n{number}\n\n",
                number.to_string().len() + 1
            );
        }
    }
    crate::plant::git_with(
        &fixture.code,
        &["fast-import", "--quiet"],
        stream.as_bytes(),
    );
    let listed = git(&fixture.code, &["rev-list", "one"]);
    let links = listed
        .lines()
        .map(|id| linked(id, KEY, &["tool-commit"], None));
    fixture.add(links.collect());
    let run = |range: &str| {
        let mut machine = watched(real(&fixture.code));
        let ran = run_on(&["resolve", range, "--json"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        (ran.json(), machine)
    };
    let (_, one) = run("two~1..two");
    let (json, many) = run("two~149..two");
    let of_code = |machine: &With<_>| {
        let calls = machine.calls.iter();
        calls.filter(|call| call.starts_with("Code: ")).count()
    };
    assert!(of_code(&many) <= of_code(&one) + 3, "{:#?}", many.calls);
    for (command, most) in [(FILES, 299), (PATCHES, 200)] {
        let given = many.given.iter();
        let given = given.filter(|(call, _)| call.contains(command));
        let given: Vec<usize> = given.map(|(_, input)| input.lines().count()).collect();
        assert_eq!(given.len(), 1);
        assert!(given[0] <= most, "{command} {given:?}");
    }
    let commits = json.get("commits").unwrap().as_array().unwrap();
    assert_eq!(commits.len(), 149);
    let with_candidate = commits
        .iter()
        .filter(|one| one.get("candidates").unwrap().as_array().unwrap().len() == 1);
    // Every commit but those of the files with another name.
    assert_eq!(with_candidate.count(), 99);
}

// REQ-NFR-005, REQ-NFR-009: more than there is memory for is read in parts, and one commit that is too large alone is left out
// and mentioned.
#[test]
fn an_answer_that_is_too_large_is_asked_for_in_parts() {
    let (fixture, original, _) = fixture();
    for number in 0..4 {
        let branch = format!("more-{number}");
        let id = change(&fixture, &branch, "x\n", &branch);
        let session = format!("codex:{number}");
        fixture.add(vec![linked(&id, &session, &["tool-commit"], None)]);
    }
    git(&fixture.code, &["checkout", "-q", "copy"]);
    let run = |arguments: &[&str], too_large| {
        let mut machine = watched(real(&fixture.code));
        machine.too_large = too_large;
        run_on(arguments, &mut machine)
    };
    let json = ["resolve", "HEAD", "--json"];
    let whole = run(&json, None);
    assert_eq!(items(&whole, "leftOut").len(), 5);
    assert!(!is_incomplete(&whole));
    for command in [FILES, PATCHES] {
        for most in [1, 2, 5] {
            assert_eq!(run(&json, Some((command, most))), whole, "{command} {most}");
        }
        let none = run(&json, Some((command, 0)));
        assert_eq!(items(&none, "leftOut"), [""; 0], "{original}");
        assert_eq!(items(&none, "written"), [format!("trailer {CODEX}")]);
        assert!(is_incomplete(&none));
        let text = run(&["resolve", "HEAD"], Some((command, 0)));
        assert!(
            text.out.contains(
                "  it could not be compared with other commits: the change is too large\n"
            ),
            "{}",
            text.out
        );
    }
}

// REQ-LINEAGE-003, REQ-NFR-006, ARCHITECTURE section 7.2: what cannot be understood is no answer, and Git's own words, which can
// have anything of the user's files, are not passed on.
#[test]
fn an_answer_that_does_not_fit_is_refused() {
    let (fixture, original, copy) = fixture();
    let run = |instead: Vec<(&'static str, Output)>| {
        let mut machine = writing(&fixture);
        machine.instead = instead;
        let arguments = ["resolve", "HEAD", "--write", "--accept-candidates"];
        run_on(&arguments, &mut machine)
    };
    let failed = Output {
        status: 128,
        stdout: Vec::new(),
        stderr: b"fatal: a secret\n".to_vec(),
    };
    let before = fixture.refs();
    let entry = format!(":100644 100644 {original} {copy} M");
    let answers = [
        ("what".to_string(), "diff-tree"),
        (format!("{entry}\0f\0"), "diff-tree"),
        (format!("{copy}\0{entry}\0"), "diff-tree"),
        (format!("{copy}\0{entry}\0f"), "diff-tree"),
        (format!("{copy}\0:100644 M\0f\0"), "diff-tree"),
        (format!("{copy}\0:1 2 3 4 M\0f\0"), "diff-tree"),
    ];
    let files = answers.map(|(answer, says)| (FILES, printed(&answer).unwrap(), says));
    let patches = [
        "what\n".to_string(),
        format!("{copy}\n"),
        format!("{copy} x\n"),
        format!("{copy} {}\n", "ab".repeat(20)),
    ]
    .map(|answer| ("patch-id --stable", printed(&answer).unwrap(), "patch-id"));
    for (command, answer, says) in files.into_iter().chain(patches) {
        let ran = run(vec![(command, answer)]);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert_eq!(
            ran.err,
            format!(
                "gitregister: 'git {says}' gave an answer that gitregister does not understand. Check that 'git version' is a released version.\n"
            )
        );
    }
    for command in [FILES, PATCHES, "patch-id --stable"] {
        let ran = run(vec![(command, failed.clone())]);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{command}");
        assert!(!ran.err.contains("secret"), "{}", ran.err);
    }
    assert_eq!(fixture.refs(), before, "something was written");
    // Git makes no patch of a change that it lists.
    let ran = run(vec![("patch-id --stable", printed("").unwrap())]);
    assert!(
        ran.out
            .contains("other commits: Git makes no patch of the change\n"),
        "{}",
        ran.out
    );
}

// REQ-NFR-005, REQ-LINEAGE-005, FORMATS section 8: in a ledger that is too large for its links to be read no candidate is looked
// for. The rest works, and nobody takes that for an answer about candidates.
#[test]
fn a_register_over_the_limits_has_no_candidates() {
    const WHY: &str =
        "No candidates were looked for: the register is too large for its links to be read.";
    let (fixture, ..) = fixture();
    fixture.overfill();
    let out = fixture.ok(&["resolve", "HEAD"]);
    assert!(out.ends_with(&format!("\n\n{WHY}\n")), "{out}");
    let out = fixture.ok(&["resolve", "HEAD~1"]);
    assert!(
        out.contains("  no session is named in the message\n"),
        "{out}"
    );
    let ran = fixture.run(&["resolve", "HEAD", "--json"]);
    let not_searched = |ran: &Ran| ran.json().get("candidatesNotSearched").unwrap().as_bool();
    assert_eq!(not_searched(&ran), Some(true));
    let refs = fixture.refs();
    let err = fixture.refused(&["resolve", "HEAD", "--write", "--accept-candidates"]);
    assert_eq!(
        err,
        format!(
            "gitregister: nothing was written. {WHY} Or leave out --accept-candidates: then the sessions that the messages name are recorded.\n"
        )
    );
    assert_eq!(fixture.refs(), refs);
    let ran = fixture.run(&["resolve", "HEAD", "--write", "--json"]);
    assert_eq!(items(&ran, "written"), [format!("trailer {CODEX}")]);
    // The links of the commits of a range are few, whatever the ledger has.
    let ran = fixture.run(&["resolve", "HEAD", "--from", "topic", "--write", "--json"]);
    assert_eq!(items(&ran, "written"), [format!("range {KEY}")]);
    assert_eq!(not_searched(&ran), Some(false));
}

// REQ-NFR-007: a record that only a newer version can read could be a link or its withdrawal, on the commit or on one with the
// same patch.
#[test]
fn records_of_a_newer_version_are_mentioned() {
    const NEWER: &str = "  also recorded by a newer gitregister: update to see everything\n";
    let newer = |id: &str| format!("{{\"commit\":\"{id}\",\"t\":\"link\",\"v\":2}}");
    for on_copy in [true, false] {
        let (fixture, _, copy) = fixture();
        // One that no readable record is about.
        let other = change(&fixture, "other", "x\n", "Other");
        git(&fixture.code, &["checkout", "-q", "copy"]);
        assert!(!is_incomplete(&fixture.run(&["resolve", "HEAD", "--json"])));
        let id = if on_copy { &copy } else { &other };
        fixture.plant(&[(&format!("links/{id}"), &newer(id))]);
        assert!(fixture.ok(&["resolve", "HEAD"]).contains(NEWER));
        assert!(is_incomplete(&fixture.run(&["resolve", "HEAD", "--json"])));
        // Not of a commit that changes something else.
        assert!(!is_incomplete(
            &fixture.run(&["resolve", "HEAD~1", "--json"])
        ));
    }
    let (fixture, ..) = fixture();
    let id = key(KEY).id().as_str().to_string();
    fixture.plant(&[(&format!("notes/{id}"), "{\"t\":\"note\",\"v\":1}")]);
    for more in [&[][..], &["--from", "topic"]] {
        let arguments = [&["resolve", "HEAD"], more].concat();
        let out = fixture.ok(&arguments);
        assert!(
            out.ends_with("so this may be incomplete: update to see everything.\n"),
            "{out}"
        );
        assert!(is_incomplete(
            &fixture.run(&[&arguments[..], &["--json"]].concat())
        ));
    }
}

// REQ-LINEAGE-002: a message can name more sessions than are read.
#[test]
fn a_message_that_names_too_many() {
    let fixture = Fixture::with_store("sha1");
    let names: String = (0..65)
        .map(|number| format!("Agent-Session: codex:{number}\n"))
        .collect();
    change(&fixture, "topic", "x\n", &format!("Many\n\n{names}"));
    let out = fixture.ok(&["resolve", "HEAD", "--write"]);
    assert_eq!(out.matches(": recorded\n").count(), 64);
    assert!(out.ends_with("  the message names more sessions than are read\n"));
    assert_eq!(fixture.ledger().len(), 64);
    assert!(is_incomplete(&fixture.run(&["resolve", "HEAD", "--json"])));
}

/// How often a command of Git was run.
fn asked(machine: &With<register_host::RealHost>, command: &str) -> usize {
    let calls = machine.calls.iter();
    calls.filter(|call| call.contains(command)).count()
}

/// Links so many commits on a branch of its own, each of which changes `f` in its own way, and gives their IDs. Every fifth
/// commit changes nothing.
fn add_many(fixture: &Fixture, count: usize) -> Vec<String> {
    let mut stream = "reset refs/heads/many\n".to_string();
    for number in 1..=count {
        let content = number - usize::from(number % 5 == 0);
        stream += &format!(
            "commit refs/heads/many\ncommitter A <a@example.com> {number} +0000\ndata 4\nmanyM 644 inline f\ndata <<END\n{content}\nEND\n\n"
        );
    }
    crate::plant::git_with(
        &fixture.code,
        &["fast-import", "--quiet"],
        stream.as_bytes(),
    );
    let listed = git(&fixture.code, &["rev-list", "--reverse", "many"]);
    let many: Vec<String> = listed.lines().map(str::to_string).collect();
    let links = many
        .iter()
        .map(|id| linked(id, "codex:many", &["tool-commit"], None));
    fixture.add(links.collect());
    let with_change = many.iter().enumerate();
    let with_change = with_change.filter(|(at, _)| (at + 1) % 5 != 0);
    with_change.map(|(_, id)| id.clone()).collect()
}

const NOT_LOOKED_AT: &str = "Git failed 500 times, on 250 commits or more, and no more were looked at; a setting that Git refuses can be the cause";
const NO_PATCHES: &str = "No candidates were looked for: Git makes no patch of the commits that would be compared. 'git show' of one of them says why.";

// REQ-NFR-005, REQ-NFR-009, ARCHITECTURE section 5.7: one commit that Git cannot compare would take the others with it, or cost a
// search among all of them.
#[test]
fn the_search_goes_on_after_a_commit_that_git_cannot_compare() {
    let (fixture, original, copy) = fixture();
    let many = add_many(&fixture, 100);
    assert_eq!(many.len(), 80);
    let candidate = format!("patch-id {KEY}: candidate not accepted");
    // Git prints the ID of the commit of which it cannot make the patch. When it cannot list the files of one it prints
    // nothing of that, and the one after the last ID is asked about alone.
    for command in [FILES, PATCHES] {
        let run = |broken: &[String], as_json: bool| {
            let mut machine = watched(real(&fixture.code));
            machine.broken = Some((command, broken.iter().cloned().collect()));
            let arguments = ["resolve", "HEAD", "--json"];
            let ran = run_on(&arguments[..2 + usize::from(as_json)], &mut machine);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""));
            assert!(!ran.out.contains("secret"));
            (ran, asked(&machine, command))
        };
        // One next to another, and with a commit between them that changes nothing.
        let some = [&many[..1], &many[10..12], &many[14..17], &many[79..]].concat();
        for broken in [&many[..0], &many[7..8], &some, &many] {
            let (ran, calls) = run(broken, true);
            assert_eq!(items(&ran, "leftOut"), [candidate.as_str()]);
            assert_eq!(is_incomplete(&ran), !broken.is_empty());
            if command == FILES {
                // Two for each, and some more where one that changes nothing stands before it.
                let most = broken.len() * 11 / 4 + 3;
                assert!(calls <= most, "{calls} for {}", broken.len());
            } else {
                // After the last commit of all there is nothing more to ask.
                let last = many.iter().chain([&original]).max();
                let is_last = last.is_some_and(|last| broken.contains(last));
                assert_eq!(calls, broken.len() + usize::from(!is_last));
            }
            let (text, _) = run(broken, false);
            let counted = match broken.len() {
                0 => continue,
                1 => "  1 linked commit could".to_string(),
                more => format!("  {more} linked commits could"),
            };
            let says = " not be compared with it: Git makes no patch of the change\n";
            assert!(text.out.contains(&(counted + says)), "{}", text.out);
            assert!(!text.out.contains(NOT_LOOKED_AT), "{}", text.out);
        }
        // The commit that is asked about.
        let (ran, _) = run(std::slice::from_ref(&copy), true);
        assert_eq!(items(&ran, "leftOut"), [""; 0]);
        assert!(is_incomplete(&ran) && ran.out.contains("\"candidatesNotSearched\":false"));
        // Git makes none at all, and does not answer for the commits that change nothing either.
        let listed = git(&fixture.code, &["rev-list", "many", "topic", "copy"]);
        let all: Vec<String> = listed.lines().map(str::to_string).collect();
        assert!(all.contains(&original) && all.len() > many.len() + 20);
        let (ran, _) = run(&all, true);
        assert!(ran.out.contains("\"candidatesNotSearched\":true"));
        assert_eq!(items(&ran, "written"), [format!("trailer {CODEX}")]);
        let (text, _) = run(&all, false);
        assert!(text.out.contains("\n\nNo candidates were looked for: "));
        assert!(!text.out.contains("could not be compared"), "{}", text.out);
    }
}

// REQ-NFR-005: Git says nothing of a commit that changes no file, such as a merge. With many of them before the one on which it
// fails it would be started for each.
#[test]
fn a_commit_that_git_cannot_list_is_found_behind_many_that_change_nothing() {
    let (fixture, original, copy) = fixture();
    let mut stream = "reset refs/heads/still\n".to_string();
    for number in 1..=300 {
        stream += &format!(
            "commit refs/heads/still\ncommitter A <a@example.com> {number} +0000\ndata 5\nstill\n"
        );
    }
    crate::plant::git_with(
        &fixture.code,
        &["fast-import", "--quiet"],
        stream.as_bytes(),
    );
    let listed = git(&fixture.code, &["rev-list", "still"]);
    let links = listed.lines();
    let links = links.map(|id| linked(id, "codex:still", &["tool-commit"], None));
    fixture.add(links.collect());
    let before = listed.lines().filter(|id| *id < original.as_str()).count();
    assert!(before >= 100, "{before}");
    let mut machine = watched(real(&fixture.code));
    machine.broken = Some((FILES, [original].into()));
    let ran = run_on(&["resolve", "HEAD"], &mut machine);
    let says =
        "  1 linked commit could not be compared with it: Git makes no patch of the change\n";
    assert!(ran.out.contains(says), "{copy} {}{}", ran.out, ran.err);
    let calls = asked(&machine, FILES);
    assert!(calls <= 40, "{calls} for {before}");
}

// REQ-NFR-005, REQ-NFR-009, ARCHITECTURE section 5.7: a setting that Git refuses for thousands of commits would start it as often,
// or commits that nobody looked at would be said to have no patch.
#[test]
fn the_search_ends_when_git_fails_too_often() {
    const MOST: usize = 500;
    let (fixture, original, copy) = fixture();
    let many = add_many(&fixture, 1_200);
    // The commit that is asked about is not one of the first, unless it is asked about first.
    assert!(many.iter().filter(|id| **id < copy).count() > MOST);
    for command in [FILES, PATCHES] {
        let run = |broken: &[String], as_json: bool| {
            let mut machine = watched(real(&fixture.code));
            machine.broken = Some((command, broken.iter().cloned().collect()));
            let arguments = ["resolve", "HEAD", "--json"];
            let ran = run_on(&arguments[..2 + usize::from(as_json)], &mut machine);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""));
            (ran, asked(&machine, command))
        };
        let all = [&many[..], std::slice::from_ref(&original)].concat();
        let with_copy = [&all[..], std::slice::from_ref(&copy)].concat();
        for (broken, is_none) in [(&all, false), (&with_copy, true)] {
            let (ran, calls) = run(broken, true);
            let expected = MOST..=MOST * 3 / 2;
            assert!(expected.contains(&calls), "{command}: {calls}");
            assert!(is_incomplete(&ran));
            // It says that none was looked for when Git made nothing at all, whatever it would make of the rest.
            let says = format!("\"candidatesNotSearched\":{is_none}");
            assert!(ran.out.contains(&says), "{command}");
            assert_eq!(items(&ran, "written"), [format!("trailer {CODEX}")]);
        }
        let (text, _) = run(&all, false);
        let count = |says: &str| {
            let mut lines = text.out.lines().filter(|line| line.ends_with(says));
            let line = lines.next().unwrap_or_else(|| panic!("{}", text.out));
            line.split_whitespace()
                .next()
                .unwrap()
                .parse::<usize>()
                .unwrap()
        };
        let failed = count("Git makes no patch of the change");
        // As the words say.
        assert!((MOST / 2..=MOST).contains(&failed), "{failed}");
        // Those that change nothing are among them when their files were not listed.
        let rest = count(NOT_LOOKED_AT);
        let linked = if command == FILES { 1_201 } else { all.len() };
        assert!(
            failed + rest <= linked && failed + rest >= all.len(),
            "{failed} {rest}"
        );
    }
}

/// `resolve` of HEAD where Git makes nothing: that is said, `--accept-candidates` is refused, and how often Git was asked for
/// the files and for patches.
fn refused_everything(fixture: &Fixture) -> [usize; 2] {
    let mut machine = watched(real(&fixture.code));
    let ran = run_on(&["resolve", "HEAD"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(
        ran.out.ends_with(&format!("\n\n{NO_PATCHES}\n")),
        "{}",
        ran.out
    );
    let json = fixture.run(&["resolve", "HEAD", "--json"]);
    assert!(json.out.contains("\"candidatesNotSearched\":true"));
    let before = fixture.refs();
    let err = fixture.refused(&["resolve", "HEAD", "--write", "--accept-candidates"]);
    assert!(err.contains(NO_PATCHES), "{err}");
    assert_eq!(fixture.refs(), before, "something was written");
    [FILES, PATCHES].map(|command| asked(&machine, command))
}

// REQ-NFR-005, REQ-LINEAGE-003, FORMATS section 8, ARCHITECTURE section 5.7: with a setting that Git refuses nothing is looked for,
// however many commits are linked, and a person hears where to look.
#[test]
fn a_refused_setting_is_told_from_damaged_commits() {
    let (fixture, ..) = fixture();
    add_many(&fixture, 700);
    // Git reads these before it looks at a commit.
    for (key, value) in [
        ("diff.renameLimit", "bad"),
        ("diff.wsErrorHighlight", "bad"),
        ("diff.indentHeuristic", "bad"),
        ("color.diff.meta", "bad"),
    ] {
        git(&fixture.code, &["config", key, value]);
        // In a partial clone a directory can be missing, and that is not why.
        for is_partial in ["false", "true"] {
            fixture.configure("remote.origin.promisor", is_partial);
            let [files, patches] = refused_everything(&fixture);
            // A failure, and the question whether Git refuses to start. `cat-file` can have said it already.
            assert!(files <= 2 && patches == 0, "{key}: {files} {patches}");
        }
        fixture.configure("remote.origin.promisor", "false");
        git(&fixture.code, &["config", "--unset", key]);
    }
    // And this one when it makes the patch of a file.
    write(
        &format!("{}/.git/info/attributes", fixture.code),
        b"* diff=d\n",
    );
    git(&fixture.code, &["config", "diff.d.xfuncname", "("]);
    let [files, patches] = refused_everything(&fixture);
    assert_eq!((files, patches), (1, 501));
}

// REQ-NFR-009, REQ-LINEAGE-003: a damaged commit ends no search: neither one that is linked, wherever it stands, nor the one that
// is asked about.
#[test]
fn one_damaged_commit_is_no_refusal() {
    let (fixture, original, copy) = fixture();
    let damaged = change(&fixture, "damaged", "x\n", "Damaged");
    git(&fixture.code, &["checkout", "-q", "copy"]);
    fixture.add(vec![linked(&damaged, "codex:x", &["tool-commit"], None)]);
    for (broken, found) in [(&damaged, 1), (&copy, 0)] {
        for command in [FILES, PATCHES] {
            let mut machine = watched(real(&fixture.code));
            machine.broken = Some((command, [broken.clone()].into()));
            let ran = run_on(&["resolve", "HEAD", "--json"], &mut machine);
            assert!(ran.out.contains("\"candidatesNotSearched\":false"));
            assert!(is_incomplete(&ran));
            assert_eq!(ran.out.matches(&original).count(), 2 * found, "{command}");
        }
    }
    // One that changes nothing has nothing to compare, so it does not matter that Git fails on each of the others.
    git(
        &fixture.code,
        &["commit", "-q", "--allow-empty", "-m", "Empty"],
    );
    let mut machine = watched(real(&fixture.code));
    machine.broken = Some((FILES, [damaged, original].into()));
    let ran = run_on(&["resolve", "HEAD", "--json"], &mut machine);
    assert!(ran.out.contains("\"candidatesNotSearched\":false"));
}

// REQ-NFR-009, REQ-LINEAGE-003, ARCHITECTURE section 5.7: a rebase of 1,000 commits, and Git fails on many of them and of their
// originals. The two have a limit each, and no patch is made of an original when Git made none of its copy.
#[test]
fn the_commits_asked_about_use_up_no_limit_of_the_linked_ones() {
    const BAD: usize = 450;
    let fixture = Fixture::with_store("sha1");
    let mut stream = String::new();
    for branch in ["old", "new"] {
        stream += &format!("reset refs/heads/{branch}\n");
        for number in 0..1_000 {
            let name = if number < BAD { "bad" } else { "good" };
            stream += &format!(
                "commit refs/heads/{branch}\ncommitter A <a@example.com> {number} +0000\ndata 3\n{branch}M 644 inline {name}\ndata <<END\n{number}\nEND\n\n"
            );
        }
    }
    let args = ["fast-import", "--quiet"];
    crate::plant::git_with(&fixture.code, &args, stream.as_bytes());
    let [old, new] = ["old", "new"].map(|branch| {
        let listed = git(&fixture.code, &["rev-list", "--reverse", branch]);
        Vec::from_iter(listed.lines().map(str::to_string))
    });
    let links = old.iter();
    let links = links.map(|id| linked(id, "codex:old", &["tool-commit"], None));
    fixture.add(links.collect());
    // Without a word of Git about the commit it takes two calls to find it, so fewer of these are within the limit.
    for (command, bad, most_calls) in [(FILES, 200, 900), (PATCHES, BAD, BAD + 1)] {
        let mut machine = watched(real(&fixture.code));
        let broken = old[..bad].iter().chain(&new[..bad]);
        machine.broken = Some((command, broken.cloned().collect()));
        let ran = run_on(&["resolve", "new~999..new", "--json"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let json = ran.json();
        let commits = json.get("commits").unwrap().as_array().unwrap().iter();
        let found = commits.filter(|one| one.get("candidates") != Some(&Json::Array(Vec::new())));
        assert_eq!(found.count(), 1_000 - bad, "{command}");
        let calls = asked(&machine, command);
        assert!(calls <= most_calls, "{command}: {calls}");
    }
}

// REQ-NFR-005, REQ-NFR-009, REQ-LINEAGE-003, FORMATS section 8: whichever commits Git fails on, and however much of an answer there
// is room for, each other commit gets its original, and what could not be compared is said, by the commit and in all.
#[test]
fn whatever_git_fails_on_nothing_else_is_missed() {
    const COUNT: usize = 12;
    let fixture = Fixture::with_store("sha1");
    let has_change = |number: usize| number % 4 != 3;
    let mut stream = String::new();
    for branch in ["old", "new"] {
        stream += &format!("reset refs/heads/{branch}\n");
        for number in 0..COUNT {
            stream += &format!(
                "commit refs/heads/{branch}\ncommitter A <a@example.com> {number} +0000\ndata 3\n{branch}"
            );
            if has_change(number) {
                let name = number % 3;
                stream += &format!("M 644 inline {name}\ndata <<END\n{number}\nEND\n");
            }
            stream += "\n";
        }
    }
    let args = ["fast-import", "--quiet"];
    crate::plant::git_with(&fixture.code, &args, stream.as_bytes());
    let [old, new] = ["old", "new"].map(|branch| {
        let listed = git(&fixture.code, &["rev-list", "--reverse", branch]);
        Vec::from_iter(listed.lines().map(str::to_string))
    });
    let links = old.iter();
    let links = links.map(|id| linked(id, "codex:old", &["tool-commit"], None));
    fixture.add(links.collect());

    // The command, for how many commits its answer has room, how many are asked about, and on which of the old and the new ones
    // it fails.
    let generate = |rng: &mut Rng, size: usize| {
        let command = *rng.pick(&[FILES, PATCHES]);
        let room = 1 + rng.below(2 * COUNT);
        let count = 1 + rng.below(COUNT - 1);
        let broken = [(); 2].map(|()| {
            let numbers = 0..COUNT;
            Vec::from_iter(numbers.filter(|_| rng.below(COUNT) < size))
        });
        (command, room, count, broken)
    };
    let holds = |(command, room, count, broken): &(&'static str, usize, usize, [Vec<usize>; 2])| {
        let [bad_old, bad_new] = broken;
        let mut machine = watched(real(&fixture.code));
        machine.too_large = Some((*command, *room));
        let bad = bad_old.iter().map(|at| &old[*at]);
        let bad = bad.chain(bad_new.iter().map(|at| &new[*at]));
        machine.broken = Some((*command, bad.cloned().collect()));
        let range = format!("new~{count}..new");
        let ran = run_on(&["resolve", &range, "--json"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));

        let asked = COUNT - count..COUNT;
        let is_file = *command == FILES;
        let is_path_of =
            |one: usize, other: usize| has_change(one) && has_change(other) && one % 3 == other % 3;
        // Those among the old ones that Git is asked about, and whether it made nothing of any commit.
        let is_given = |number: usize| is_file || asked.clone().any(|one| is_path_of(one, number));
        let is_new_given = |number: &usize| is_file || has_change(*number);
        let given_old = Vec::from_iter((0..COUNT).filter(|number| is_given(*number)));
        let given_new = Vec::from_iter(asked.clone().filter(is_new_given));
        let is_made = |given: &[usize], bad: &[usize]| {
            let mut made = given.iter().filter(|number| !bad.contains(number));
            made.any(|number| has_change(*number))
        };
        let has_bad = |given: &[usize], bad: &[usize]| given.iter().any(|one| bad.contains(one));
        let is_none = !is_made(&given_old, bad_old)
            && !is_made(&given_new, bad_new)
            && has_bad(&given_old, bad_old)
            && has_bad(&given_new, bad_new);
        let json = ran.json();
        assert_eq!(
            json.get("candidatesNotSearched"),
            Some(&Json::Bool(is_none))
        );

        let commits = json.get("commits").unwrap().as_array().unwrap();
        assert_eq!(commits.len(), *count);
        // The last one is the first of the answer.
        for (number, one) in asked.clone().rev().zip(commits) {
            let is_bad = bad_new.contains(&number) && is_new_given(&number);
            let candidates = one.get("candidates").unwrap().as_array().unwrap().iter();
            let found = candidates.map(|one| one.get("origin").and_then(Json::as_str).unwrap());
            let is_found = has_change(number) && !is_bad && !bad_old.contains(&number);
            let expected = is_found.then_some(old[number].as_str());
            assert_eq!(Vec::from_iter(found), Vec::from_iter(expected), "{number}");
            // Of an old one without a list of its files nobody knows whether they are the same.
            let mut bad = bad_old.iter();
            let is_unsure = bad.any(|other| is_file || is_path_of(number, *other));
            let expected = is_bad || (has_change(number) && is_unsure);
            let says = one.get("mayBeIncomplete");
            assert_eq!(says, Some(&Json::Bool(expected)), "{number}");
        }
        true
    };
    check(120, COUNT, generate, holds);
}

// REQ-LINEAGE-003, REQ-INST-005, ARCHITECTURE section 5.7: a commit that got its link from its message can be a candidate now, and
// was none when this run looked.
#[test]
fn a_second_run_can_find_more_and_that_is_said() {
    const SAYS: &str = "\n\nLinks were recorded from messages. Another run can now find these commits as candidates for others.\n";
    let accept = ["resolve", "copy", "twin", "--write", "--accept-candidates"];
    let fixture = || {
        let (fixture, _, copy) = fixture();
        let twin = change(&fixture, "twin", "x\n", "Twin");
        (fixture, copy, twin)
    };
    let (one, copy, twin) = fixture();
    let out = one.ok(&accept);
    assert!(out.ends_with(SAYS), "{out}");
    // It holds: the commit is the origin of a link then.
    let out = one.ok(&accept);
    assert!(
        out.contains(&format!("candidate {}", &copy[..12])),
        "{twin} {out}"
    );
    // No message gave a link.
    assert!(!out.contains(SAYS), "{out}");
    for arguments in [
        &accept[..4],
        &accept[..3],
        &["resolve", "twin", "--write", accept[4]],
    ] {
        let (other, ..) = fixture();
        assert!(!other.ok(arguments).contains(SAYS), "{arguments:?}");
    }
    let (other, ..) = fixture();
    let json = [&accept[..], &["--json"]].concat();
    assert!(!other.ok(&json).contains("Links were recorded"));
}

// REQ-NFR-005: Git that refused every patch at the first look is not asked for them again under the lock.
#[test]
fn a_search_that_ended_is_not_begun_again() {
    let (fixture, original, copy) = fixture();
    let mut machine = writing(&fixture);
    machine.broken = Some((PATCHES, [original, copy].into()));
    let ran = run_on(&["resolve", "HEAD", "--write", "--json"], &mut machine);
    assert_eq!(items(&ran, "written"), [format!("trailer {CODEX}")]);
    assert_eq!(asked(&machine, PATCHES), 2);

    // In a partial clone the directories are missing that nobody fetched, and no commit is looked for.
    let (fixture, original, copy) = self::fixture();
    fixture.configure("remote.origin.promisor", "true");
    let mut machine = watched(real(&fixture.code));
    machine.broken = Some((FILES, [original, copy].into()));
    let ran = run_on(&["resolve", "HEAD"], &mut machine);
    assert!(
        ran.out
            .ends_with("this partial clone lacks directories of the history.\n"),
        "{}{}",
        ran.out,
        ran.err
    );
    // And once whether Git refuses to start.
    assert_eq!(asked(&machine, FILES), 2);
}

// REQ-LINEAGE-005, REQ-STORE-007: what was compared at the first look is not lost when a commit that is linked meanwhile is
// damaged. Git fails on all that is new then, and not on everything.
#[test]
fn a_damaged_commit_that_is_linked_meanwhile_ends_no_search() {
    for command in [FILES, PATCHES] {
        let (fixture, ..) = fixture();
        let third = change(&fixture, "third", "x\n", "Third");
        git(&fixture.code, &["checkout", "-q", "copy"]);
        let fixture = Rc::new(fixture);
        let mut machine = writing(&fixture);
        machine.broken = Some((command, [third.clone()].into()));
        let (theirs, is_done) = (fixture.clone(), Cell::new(false));
        machine.meanwhile = Some(Box::new(move |args| {
            if args.first() == Some(&"patch-id") && !is_done.replace(true) {
                theirs.add(vec![linked(&third, "codex:new", &["tool-commit"], None)]);
            }
        }));
        let accept = "--accept-candidates";
        let ran = run_on(
            &["resolve", "HEAD", "--json", "--write", accept],
            &mut machine,
        );
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{command}");
        let expected = [format!("trailer {CODEX}"), format!("patch-id {KEY}")];
        assert_eq!(items(&ran, "written"), expected);
        assert!(is_incomplete(&ran));
    }
}

// REQ-LINEAGE-003, ARCHITECTURE section 5.7: a commit whose only session came by an equal patch can give nothing, so nothing is
// missing when Git cannot compare it.
#[test]
fn a_damaged_copy_is_not_missed() {
    let (fixture, original, _) = fixture();
    let twin = change(&fixture, "twin", "x\n", "Twin");
    git(&fixture.code, &["checkout", "-q", "copy"]);
    let run = || {
        let mut machine = watched(real(&fixture.code));
        machine.broken = Some((PATCHES, [twin.clone()].into()));
        run_on(&["resolve", "HEAD", "--json"], &mut machine)
    };
    fixture.add(vec![linked(&twin, KEY, &["patch-id"], Some(&original))]);
    let ran = run();
    assert!(!is_incomplete(&ran), "{}", ran.out);
    assert_eq!(items(&ran, "leftOut").len(), 1);
    fixture.add(vec![linked(&twin, CODEX, &["tool-commit"], None)]);
    assert!(is_incomplete(&run()));
}

// REQ-LINK-003, REQ-QUERY-006, ARCHITECTURE section 5.7: a person hears that there is nothing to read of a session that is
// recorded, as from `link`.
#[test]
fn a_purged_session_is_recorded_and_said() {
    const SAYS: &str = "  (the content of the session was purged)\n";
    let (fixture, original, copy) = fixture();
    let [from, id] = [&original[..12], &copy[..12]];
    fixture.add(vec![tombstone(CODEX, None)]);
    let preview = fixture.ok(&["resolve", "HEAD"]);
    let line = format!("{id}  Copy\n  {CODEX}  named in the message: ");
    assert!(preview.starts_with(&format!("{line}not recorded yet{SAYS}")));
    // The candidate was not purged, and it is not recorded.
    assert_eq!(preview.matches(SAYS).count(), 1);
    let out = fixture.ok(&["resolve", "HEAD", "--write"]);
    assert!(out.starts_with(&format!("{line}recorded{SAYS}")), "{out}");
    let out = fixture.ok(&["resolve", "HEAD"]);
    assert!(!out.contains(SAYS), "{out}");
    // The ledger is read in part, and no message names this one.
    let from_topic = ["resolve", "HEAD", "--from", "topic"];
    assert!(!fixture.ok(&from_topic).contains(SAYS));
    fixture.add(vec![tombstone(KEY, None)]);
    let line = format!("  {KEY}  from {from}: ");
    let out = fixture.ok(&from_topic);
    assert!(
        out.contains(&format!("{line}not recorded yet{SAYS}")),
        "{out}"
    );
    let out = fixture.ok(&[&from_topic[..], &["--write"]].concat());
    assert!(out.contains(&format!("{line}recorded{SAYS}")), "{out}");
}

// REQ-LINEAGE-003, REQ-LINEAGE-005: with several candidates a person can only take all of them, or does not know how to take one.
// Its first digits can be the name of a branch.
#[test]
fn one_of_several_candidates_can_be_taken() {
    const SAYS: &str = "    '--from <candidate>' instead of '--accept-candidates' records the sessions of that one alone\n";
    let (fixture, original, copy) = fixture();
    let accept =
        format!("'gitregister resolve {copy} --write --accept-candidates' also records the");
    let candidate =
        |session: &str, id: &str| format!("  {session}  candidate {id}, an equal patch: ");
    let out = fixture.ok(&["resolve", "HEAD"]);
    assert!(out.contains(&format!("{accept} candidate\n")) && !out.contains(SAYS));
    // Nobody is told to type this one.
    assert!(out.contains(&candidate(KEY, &original[..12])), "{out}");
    let other = change(&fixture, "other", "x\n", "Other");
    git(&fixture.code, &["checkout", "-q", "copy"]);
    // Two sessions of one candidate are not two candidates.
    fixture.add(vec![linked(
        &original,
        "codex:more",
        &["tool-commit"],
        None,
    )]);
    assert!(!fixture.ok(&["resolve", "HEAD"]).contains(SAYS));
    fixture.add(vec![linked(&other, "codex:other", &["tool-commit"], None)]);
    for more in [&[][..], &["--write"]] {
        let out = fixture.ok(&[&["resolve", "HEAD"], more].concat());
        assert!(
            out.contains(&format!("{accept} candidates\n{SAYS}")),
            "{out}"
        );
        for (session, id) in [
            (KEY, &original),
            ("codex:more", &original),
            ("codex:other", &other),
        ] {
            assert!(out.contains(&candidate(session, id)), "{out}");
        }
    }
    let ran = fixture.run(&["resolve", "HEAD", "--from", &other, "--write", "--json"]);
    assert_eq!(items(&ran, "written"), ["range codex:other"]);
    let out = fixture.ok(&["resolve", "HEAD", "--write", "--accept-candidates"]);
    assert!(!out.contains(SAYS), "{out}");
}

// REQ-LINEAGE-003, ARCHITECTURE section 5.7: a person would not know that the commit that is named is one of several.
#[test]
fn how_many_other_commits_have_an_equal_patch_is_said() {
    let (fixture, original, _) = fixture();
    let mut ids = vec![original];
    for says in [" (1 other has one too)", " (2 others have one too)"] {
        let branch = format!("more-{}", ids.len());
        let id = change(&fixture, &branch, "x\n", &branch);
        fixture.add(vec![linked(&id, KEY, &["tool-commit"], None)]);
        ids.push(id);
        git(&fixture.code, &["checkout", "-q", "copy"]);
        let first = ids.iter().min().unwrap();
        let out = fixture.ok(&["resolve", "HEAD"]);
        let line = format!(
            "  {KEY}  candidate {}, an equal patch{says}: left out, candidate not accepted\n",
            &first[..12]
        );
        assert!(out.contains(&line), "{out}");
        assert_eq!(out.matches("  candidate ").count(), 1, "{out}");
        let json = fixture.run(&["resolve", "HEAD", "--json"]);
        assert_eq!(items(&json, "leftOut").len(), 1);
        assert_eq!(json.out.matches("\"sessions\":[").count(), 1);
    }
    let accept = ["resolve", "HEAD", "--write", "--accept-candidates"];
    let out = fixture.ok(&accept);
    assert!(
        out.contains("an equal patch (2 others have one too): recorded\n"),
        "{out}"
    );
}

// REQ-LINEAGE-002, FORMATS section 8: with `--from` the ledger is read in part, and a session that a message names has its entry
// there all the same.
#[test]
fn a_named_session_has_its_entry_with_a_range_too() {
    let fixture = Fixture::with_store("sha1");
    let original = change(&fixture, "topic", "x\n", "Original");
    let message = format!("Copy\n\nAgent-Session: {CODEX}\nAgent-Session: {KEY}\n");
    change(&fixture, "copy", "x\n", &message);
    fixture.imported(EXAMPLE);
    fixture.add(vec![linked(
        &original,
        "codex:other",
        &["tool-commit"],
        None,
    )]);
    for more in [&[][..], &["--from", "topic"]] {
        let ran = fixture.run(&[&["resolve", "HEAD", "--json"], more].concat());
        let json = ran.json();
        let commit = &json.get("commits").unwrap().as_array().unwrap()[0];
        let named = commit.get("named").unwrap().as_array().unwrap().iter();
        let named = named.map(|one| {
            let key = one.get("key").unwrap().as_str().unwrap().to_string();
            (key, one.get("hasEntry").unwrap().as_bool().unwrap())
        });
        let expected = [(CODEX.to_string(), false), (KEY.to_string(), true)];
        assert_eq!(Vec::from_iter(named), expected, "{more:?}");
    }
}
