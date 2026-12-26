//! What a push came to when the remote did not say it plainly, and that no sentence says something else than the numbers beside it
//! (ARCHITECTURE section 5.5, "What a push did").

use std::rc::Rc;

use super::races::{after_reading, on_consent};
use super::*;
use crate::recorded::tombstone;

/// A program for the remote's side of a push that ends at once from the `from`th push on.
fn cut_pushes(two: &Two, from: usize) {
    let (cut, seen) = (two.a.dir.at("cut"), two.a.dir.at("seen"));
    two.a.script(
        &cut,
        &format!(
            "echo x >> '{seen}'; [ $(wc -l < '{seen}') -ge {from} ] && exit 1\nexec git-receive-pack \"$@\""
        ),
    );
    git(&two.a.code, &["config", "remote.origin.receivepack", &cut]);
}

// REQ-SYNC-005: the place for pushes does not answer, and the one for looks does. Nobody refused anything, so nobody has to be asked,
// nothing is remembered, and the next run tries again.
#[test]
fn a_push_that_reached_nobody_is_not_a_refusal() {
    for git_program in gits() {
        for is_cut in [false, true] {
            let two = Two::new(git_program.clone());
            match is_cut {
                true => cut_pushes(&two, 1),
                false => {
                    let away = two.a.dir.at("away.git");
                    let set = ["remote", "set-url", "--push", "origin", &away];
                    git(&two.a.code, &set);
                }
            }
            two.a.ok(&["share", "origin", "all"]);
            two.a.did("codex:1", "one", 1, "HEAD");
            let one = two.sync(&two.a, &[], 2);
            assert_eq!(ends(&one), as_ends("no ledger", "unreachable"));
            assert_eq!((sent(&one), two.a.error()), ([0; 4], None));
            let error = text(&one, "error");
            assert!(
                !error.contains("refused") && !error.contains("ask for"),
                "{error}"
            );
            assert!(two.refs().is_empty() && two.a.trusted().is_none());
            let unset = match is_cut {
                true => ["config", "--unset", "remote.origin.receivepack"],
                false => ["config", "--unset", "remote.origin.pushurl"],
            };
            git(&two.a.code, &unset);
            two.a.ok(&["share", "origin", "all"]);
            assert_eq!(sent(&two.sync(&two.a, &[], 0)), [1, 1, 0, 0]);
        }
    }
}

// REQ-SYNC-005: the same for the transcripts, after the ledger was taken. It is there and counts.
#[test]
fn transcripts_that_reached_nobody_are_sent_by_the_next_run() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    cut_pushes(&two, 2);
    let one = two.sync(&two.a, &[], 2);
    assert_eq!(ends(&one), as_ends("no ledger", "unreachable"));
    assert_eq!((sent(&one), transcripts(&one).len()), ([1, 1, 0, 0], 0));
    assert_eq!((two.refs().len(), two.a.error()), (1, None));
    is_no_contradiction(&two.run(&two.a, &["sync", "origin"]));
    git(
        &two.a.code,
        &["config", "--unset", "remote.origin.receivepack"],
    );
    assert_eq!(transcripts(&two.sync(&two.a, &[], 0)), ["codex:1"]);
}

// REQ-SYNC-005: Git says nothing about the push, and the remote has it. It was taken, and is counted.
#[test]
fn a_push_without_an_answer_that_is_there_was_taken() {
    let mut two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    let program = two.a.dir.at("bin/git");
    let real_git = two.git.display();
    let script = format!(
        "case \" $* \" in *' push '*) '{real_git}' \"$@\" > /dev/null 2>&1; exit 1;; esac\nexec '{real_git}' \"$@\""
    );
    two.a.script(&program, &script);
    two.git = program.into();
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(ends(&one), as_ends("no ledger", "done"));
    assert_eq!((sent(&one), number(&one, "tries")), ([1, 1, 0, 0], 1));
    assert_eq!(transcripts(&one), ["codex:1"]);
    assert_eq!((two.refs().len(), two.a.kept()), (2, two.refs()));
    // A ref that is gone was deleted.
    two.a.add(vec![tombstone("codex:1", None)]);
    let one = two.sync(&two.a, &[], 0);
    assert_eq!((list(&one, "refs").len(), number(&one, "tries")), (1, 1));
    assert_eq!((two.refs().len(), two.a.kept()), (1, two.refs()));
}

// REQ-SYNC-005: the remote says no and is gone before it can be looked at again, so what it has is not known. That is not a push that
// was taken, and nothing is remembered.
#[test]
fn a_push_whose_end_is_not_known_is_not_counted() {
    for (hook, condition, expected) in [
        ("pre-receive", "true", [0; 4]),
        (
            "update",
            "case \"$1\" in refs/register/sessions/*) true;; *) false;; esac",
            [1, 1, 0, 0],
        ),
    ] {
        let two = Two::sharing("all", gits()[0].clone());
        two.a.did("codex:1", "one", 1, "HEAD");
        let (gone, look) = (two.a.dir.at("gone"), two.a.dir.at("look"));
        two.hook(
            hook,
            &format!("if {condition}; then : > '{gone}'; exit 1; fi"),
        );
        two.a.script(
            &look,
            &format!("[ -e '{gone}' ] && exit 1\nexec git-upload-pack \"$@\""),
        );
        git(&two.a.code, &["config", "remote.origin.uploadpack", &look]);
        let one = two.sync(&two.a, &[], 2);
        assert_eq!(text(&one, "published"), "unreachable");
        assert_eq!((sent(&one), transcripts(&one).len()), (expected, 0));
        assert_eq!(two.a.error(), None);
        let there = expected.iter().sum::<u64>() > 0;
        assert_eq!(
            (two.refs().len(), two.a.trusted().is_some()),
            (there.into(), there)
        );
    }
}

/// The path of the object with the transcript of a session in the store.
fn transcript_file(of: &Fixture, session: &str) -> String {
    let files = git(of.store(), &["ls-tree", "-r", &session_name(session)]);
    let file = files.lines().find(|line| line.contains("transcript"));
    let id = file.unwrap().split([' ', '\t']).nth(2).unwrap().to_string();
    format!("{}/objects/{}/{}", of.store(), &id[..2], &id[2..])
}

// REQ-SYNC-005, REQ-STORE-007: a fault of this clone that a push finds is no fault of the remote. It is said, and nothing about the
// remote is remembered.
#[test]
fn a_push_that_this_clone_cannot_make_is_not_remembered() {
    let two = history::in_step(gits()[0].clone());
    history::mirror(&two);
    let file = transcript_file(&two.a, "codex:1");
    let bytes = fs::read(&file).unwrap();
    fs::remove_file(&file).unwrap();
    let ran = two.run(&two.a, &["sync", "--restore", "origin", "--json"]);
    assert_eq!(ran.status, 2);
    let one = about(&ran, "origin");
    assert_eq!(
        (text(&one, "published"), two.a.error()),
        ("not tried".into(), None)
    );
    assert!(
        text(&one, "error").contains("gitregister repair")
            || text(&one, "error").contains("git register repair")
    );
    assert!(
        !text(&one, "error").contains("its ledger is not valid"),
        "{one:?}"
    );
    assert_eq!((two.refs().len(), sent(&one)), (1, [1, 1, 0, 0]));
    fs::write(&file, bytes).unwrap();
    assert_eq!(transcripts(&two.sync(&two.a, &[], 0)), ["codex:1"]);
}

/// An output that has a line about what was sent says nowhere that nothing was.
#[track_caller]
fn is_no_contradiction(ran: &Ran) {
    let said = format!("{}{}", ran.out, ran.err).to_lowercase();
    let is_sent = said.contains("  sent: ") || said.contains("\"links\":1");
    for word in [
        "nothing was sent",
        "nothing is sent",
        "nothing was fetched",
        "nothing was pushed",
    ] {
        assert!(!is_sent || !said.contains(word), "{word}: {said}");
    }
}

// REQ-NFR-008, REQ-SYNC-005: the user stops the run between the two pushes, in different ways. What went is said, and beside it nothing
// that denies it.
#[test]
fn no_output_denies_what_was_sent() {
    let ways: [(&str, &[&[&str]]); 5] = [
        ("not shared", &[&["share", "origin", "none"]]),
        (
            "share again",
            &[&["git", "remote", "set-url", "--push", "origin", "/gone.git"]],
        ),
        (
            "unfit",
            &[
                &[
                    "git", "remote", "set-url", "--add", "--push", "origin", "/a.git",
                ],
                &[
                    "git", "remote", "set-url", "--add", "--push", "origin", "/b.git",
                ],
            ],
        ),
        (
            "unreachable",
            &[&["share", "origin", "all", "--commits", "gone"]],
        ),
        (
            "share again",
            &[&["git", "config", "register.origin.share", "most"]],
        ),
    ];
    for (published, commands) in ways {
        for more in [&[][..], &["--json"]] {
            let two = Two::sharing("all", gits()[0].clone());
            git(&two.a.code, &["remote", "add", "gone", "/gone.git"]);
            two.a.did("codex:1", "one", 1, "HEAD");
            let a = two.a.code.clone();
            let mut machine = two.machine(&two.a);
            // The ledger was taken, and is noted here.
            after_reading(&mut machine, 2, "/trusted", move || {
                for command in commands {
                    match command.split_first() {
                        Some((&"git", arguments)) => drop(git(&a, arguments)),
                        _ => assert_eq!(run_on(command, real(&a)).status, 0),
                    }
                }
            });
            let ran = run_on(&[&["sync", "origin"], more].concat(), &mut machine);
            assert_eq!(ran.status, if published == "not shared" { 0 } else { 2 });
            assert!(ran.out.contains(published), "{published}: {}", ran.out);
            assert_eq!(two.refs().len(), 1);
            is_no_contradiction(&ran);
        }
    }
}

/// Removes an object from the store of the first clone, as a damaged disk does.
fn lose(two: &Two, id: &str) {
    let (directory, name) = id.split_at(2);
    fs::remove_file(format!("{}/objects/{directory}/{name}", two.a.store())).unwrap();
}

// REQ-NFR-008, REQ-SYNC-005: the store lost a part of what is to be pushed after the ledger. What went is said, and what did not.
#[test]
fn an_object_that_the_store_lost_denies_nothing_that_was_sent() {
    let refused = |ran: &Ran, says: &[&str]| {
        assert_eq!(ran.status, 2, "{}{}", ran.out, ran.err);
        assert!(ran.out.contains("  sent: 1 "), "{}", ran.out);
        for says in says {
            assert!(ran.err.contains(says), "{says}: {}", ran.err);
        }
        is_no_contradiction(ran);
    };
    let session = session_name("codex:1");

    let two = history::in_step(gits()[0].clone());
    history::mirror(&two);
    let files = git(two.a.store(), &["ls-tree", "-r", &session]);
    let line = files.lines().find(|line| line.contains("transcript"));
    let lost = line.unwrap().split([' ', '\t']).nth(2).unwrap().to_string();
    lose(&two, &lost);
    let ran = two.run(&two.a, &["sync", "origin", "--restore"]);
    refused(&ran, &[&session, &lost, "push was not made", "repair"]);
    assert_eq!(two.refs().len(), 1);

    // The commit that the ref of the session is to be moved from.
    let two = Rc::new(history::in_step(gits()[0].clone()));
    two.a.did("codex:1", "one", 2, "HEAD");
    let old = two.session_on_remote("codex:1").unwrap();
    let mut machine = two.machine(&two.a);
    let (others, lost) = (Rc::clone(&two), old.clone());
    on_consent(&mut machine, move |count| {
        if count == 3 {
            lose(&others, &lost);
        }
    });
    let ran = run_on(&["sync", "origin"], &mut machine);
    refused(&ran, &[&session, &old, "push was not made", "fetch"]);
    assert_eq!(two.session_on_remote("codex:1"), Some(old));
}

// REQ-NFR-008: the text form names the same commit as the document, also after a push, and when a later push was refused.
#[test]
fn the_text_names_the_ledger_that_is_there_now() {
    let two = Two::sharing("all", gits()[0].clone());
    let there = |ran: &Ran, fetched: &str| {
        let commit = &refs(&two.remote, LEDGER_REF)[0].1[..10];
        let line = format!("origin  {fetched}  ({commit})\n");
        assert!(ran.out.starts_with(&line), "{line}{}", ran.out);
    };
    two.a.did("codex:1", "one", 1, "HEAD");
    there(&two.run(&two.a, &["sync"]), "no ledger");
    two.a.did("codex:2", "one", 1, "HEAD");
    there(&two.run(&two.a, &["sync"]), "unchanged");
    there(&two.run(&two.a, &["sync"]), "unchanged");
    two.a.did("codex:3", "one", 1, "HEAD");
    two.hook(
        "update",
        "case \"$1\" in refs/register/sessions/*) exit 1;; esac",
    );
    let ran = two.run(&two.a, &["sync"]);
    assert_eq!(ran.status, 2);
    there(&ran, "unchanged");
}

// REQ-SYNC-003: the document names the commit that the remote has after the run, whoever made it.
#[test]
fn the_document_names_the_ledger_that_is_there_now() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let there = |one: &Json| {
        let there = refs(&two.remote, LEDGER_REF);
        assert_eq!(text(one, "ledger"), there[0].1);
    };
    for number in 1..3 {
        two.a.did(&format!("codex:{number}"), "one", 1, "HEAD");
        there(&two.sync(&two.a, &[], 0));
    }
    there(&two.sync(&two.a, &[], 0));
    history::mirror(&two);
    there(&two.sync(&two.a, &["--restore"], 0));
    // A push that was not taken changes nothing there.
    two.a.did("codex:3", "one", 1, "HEAD");
    two.hook("pre-receive", "exit 1");
    there(&two.sync(&two.a, &[], 2));
}

// REQ-STORE-006, REQ-NFR-008: another command takes the store while the remote takes the ledger, and keeps it for longer than this one
// waits. What went is said, and nothing is said of a fetch.
#[test]
fn a_store_that_is_taken_after_a_push_is_said_as_it_is() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    let (go, held, done) = (
        two.a.dir.at("go"),
        two.a.dir.at("held"),
        two.a.dir.at("done"),
    );
    two.hook(
        "post-receive",
        &format!(": > '{go}'; while [ ! -e '{held}' ]; do sleep 0.02; done"),
    );
    let (lock, code) = (two.a.layout().lock(), two.a.code.clone());
    let ran = std::thread::scope(|scope| {
        scope.spawn(|| {
            use register_host::Host;
            let until = |path: &str| {
                while !fs::exists(path).unwrap() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            };
            until(&go);
            let mut host = real(&code);
            crate::take(&mut host, &lock);
            fs::write(&held, "").unwrap();
            until(&done);
            host.unlock(&lock).unwrap();
        });
        let ran = run_on(&["sync", "origin"], Counted::new(&two.a, &two.git).host());
        fs::write(&go, "").unwrap();
        fs::write(&done, "").unwrap();
        ran
    });
    assert_eq!(ran.status, 2);
    assert!(
        ran.out.contains("  sent: 1 link, 1 session record"),
        "{}",
        ran.out
    );
    assert!(
        ran.err.contains("another gitregister command is running"),
        "{}",
        ran.err
    );
    is_no_contradiction(&ran);
    fs::remove_file(format!("{}/hooks/post-receive", two.remote)).unwrap();
    assert_eq!(transcripts(&two.sync(&two.a, &[], 0)), ["codex:1"]);
}
