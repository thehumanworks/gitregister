//! What changes between the selection and a push: decisions of the user, places, and records of other commands (ARCHITECTURE
//! section 5.5). Nothing goes by an answer that no longer holds.

mod cut;
mod links;
mod restored;

use std::cell::Cell;
use std::rc::Rc;

use super::races::{after_reading, on_consent};
use super::*;
use crate::make::link;
use crate::recorded::tombstone;

// REQ-PRIV-004, REQ-SYNC-001: a push from a partial clone waits for the lock of the store. What the user decides while it waits
// holds, so the question is asked with the lock.
#[test]
fn what_the_user_decides_while_a_push_waits_for_the_lock_holds() {
    for git_program in gits().into_iter().take(1) {
        for decides in [&["private", "codex:1"][..], &["share", "origin", "none"]] {
            let two = Two::new(git_program.clone());
            let of = two.partial();
            of.did("codex:1", "one", 1, "HEAD");
            of.ok(&["share", "origin", "all"]);
            // The last lock before the first push is the one for it.
            let mut machine = two.machine(&of);
            two.sync_on(&mut machine, &["--dry-run"], 0);
            drop(machine);
            let locks = Rc::new(Cell::new(0));
            let mut machine = two.machine(&of);
            let (seen, code) = (Rc::clone(&locks), of.code.clone());
            machine.before_lock = Some(Box::new(move || {
                seen.set(seen.get() + 1);
                // One for the look, one for the commit that is to be sent, and this one.
                if seen.get() == 3 {
                    let ran = run_on(decides, real(&code));
                    assert_eq!(ran.status, 0, "{}", ran.err);
                }
            }));
            let one = two.sync_on(&mut machine, &[], 0);
            assert!(locks.get() >= 3);
            assert_eq!((sent(&one), two.refs()), ([0; 4], vec![]), "{decides:?}");
            assert_eq!(number(&one, "tries"), 2);
            let first_push = machine.git.iter().position(|line| line.contains(" push "));
            assert_eq!(first_push, None);
        }
    }
}

// REQ-SYNC-002, REQ-STORE-006: from a partial clone everything goes too, each push with the lock of the store, which was asked
// for before Git was started.
#[test]
fn a_push_from_a_partial_clone_has_the_lock() {
    let two = Two::new(gits()[0].clone());
    let of = two.partial();
    of.did("codex:1", "one", 1, "HEAD");
    of.ok(&["share", "origin", "all"]);
    let mut machine = two.machine(&of);
    let one = two.sync_on(&mut machine, &[], 0);
    assert_eq!((sent(&one), two.refs().len()), ([1, 1, 0, 0], 2));
    let is_push = |at: &usize| machine.git[*at].contains(" push ");
    let is_consent_question = |line: &String| line.contains("register\\..*");
    for push in (0..machine.git.len()).filter(is_push) {
        // Nobody can take it between the question and the push.
        let last = machine.git_before_lock.iter().filter(|at| **at <= push);
        let last = *last.max().unwrap();
        let asked = machine.git[last..push]
            .iter()
            .filter(|line| is_consent_question(line));
        assert_eq!(asked.count(), 1, "{:#?}", &machine.git[last..=push]);
    }
}

// REQ-SYNC-001: the remote gets another URL, and the user agrees to that one, between the two pushes. The transcripts must not go
// to a place that has no ledger for them.
#[test]
fn another_place_that_was_agreed_to_meanwhile_starts_the_run_again() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    let other = two.a.dir.at("other.git");
    git("/", &["init", "-q", "--bare", &other]);
    let (a, to) = (two.a.code.clone(), other.clone());
    let mut machine = two.machine(&two.a);
    after_reading(&mut machine, 2, "/trusted", move || {
        git(&a, &["remote", "set-url", "origin", &to]);
        let ran = run_on(&["share", "origin", "all"], real(&a));
        assert_eq!(ran.status, 0, "{}", ran.err);
    });
    let one = two.sync_on(&mut machine, &[], 2);
    assert_eq!(refs(&other, "refs/"), []);
    assert_eq!(
        (ends(&one), number(&one, "tries")),
        (as_ends("missing", "not tried"), 2)
    );
    // The old place has what it took.
    assert_eq!((sent(&one), two.refs().len()), ([1, 1, 0, 0], 1));
}

// REQ-SYNC-005, REQ-PRIV-001, REQ-PRIV-005: what another command records after the selection counts for each push: a purge, and that
// the session worked elsewhere too.
#[test]
fn what_is_recorded_meanwhile_holds() {
    let runs = |purges: bool, at: usize| {
        let two = Rc::new(Two::sharing("all", gits()[0].clone()));
        two.a.did("codex:1", "one", 1, "HEAD");
        let others = Rc::clone(&two);
        let mut machine = two.machine(&two.a);
        on_consent(&mut machine, move |count| {
            if count == at && purges {
                others.a.add(vec![tombstone("codex:1", None)]);
            } else if count == at {
                let elsewhere = others.a.worked_here("codex:1", "one", 1)
                    + "{\"kind\":\"tool\",\"tool\":{\"name\":\"Edit\",\"args\":{\"path\":\"/elsewhere/a\"}},\"files\":[\"/elsewhere/a\"]}\n";
                others.a.imported(&elsewhere);
            }
        });
        let one = two.sync_on(&mut machine, &[], 0);
        assert_eq!(number(&one, "tries"), 2, "{one:?}");
        assert_eq!((transcripts(&one), two.a.error()), (vec![], None));
        assert_eq!(two.session_on_remote("codex:1"), None);
        (sent(&one), held(&one), two.refs().len())
    };
    let held_for = |why: &str| vec![format!("record {why}"), format!("session {why}")];
    assert_eq!(runs(true, 2), ([0; 4], held_for("purged"), 0));
    assert_eq!(runs(false, 2), ([0; 4], held_for("mixed scope"), 0));
    // The ledger is there by then, and a purge reaches it.
    assert_eq!(runs(true, 3), ([1, 1, 0, 1], vec![], 1));
    let (sent, held, refs) = runs(false, 3);
    assert_eq!((sent, refs), ([1, 1, 0, 0], 1));
    assert_eq!(held, ["session mixed scope"]);
}

// REQ-SYNC-001: another remote is to say what is published. The commits that were selected by the first one's answer wait.
#[test]
fn another_answer_to_what_is_published_holds() {
    let two = Two::new(gits()[0].clone());
    let place = |name: &str| {
        let path = two.a.dir.at(&format!("{name}.git"));
        git("/", &["init", "-q", "--bare", &path]);
        git(&two.a.code, &["remote", "add", name, &path]);
        path
    };
    let records = place("records");
    place("empty");
    two.a.did("codex:1", "one", 1, "HEAD");
    let share = ["share", "records", "ledger", "--commits"];
    two.a.ok(&[&share[..], &["origin"]].concat());
    let a = two.a.code.clone();
    let mut machine = two.machine(&two.a);
    // The look is over, and the consent is read once more before the push.
    after_reading(&mut machine, 1, "/trusted", move || {
        let ran = run_on(&[&share[..], &["empty"]].concat(), real(&a));
        assert_eq!(ran.status, 0, "{}", ran.err);
    });
    let ran = run_on(&["sync", "records", "--json"], &mut machine);
    assert_eq!(ran.status, 0, "{}", ran.err);
    let one = about(&ran, "records");
    assert_eq!(held(&one), ["record unpublished", "session unpublished"]);
    assert_eq!((sent(&one), number(&one, "tries")), ([0; 4], 2));
    assert!(refs(&records, "refs/").is_empty());
}

// REQ-SYNC-004: the ref of a session that somebody else made between the look and the push is looked at again, and has both states
// in the end.
#[test]
fn a_transcript_that_somebody_was_faster_with_is_sent_again() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.b.did("codex:1", "other", 2, "HEAD");
    let b = two.b.code.clone();
    let mut machine = two.machine(&two.a);
    on_consent(&mut machine, move |count| {
        if count == 3 {
            let ran = run_on(&["sync", "origin"], &mut Disturbed::new(&b));
            assert_eq!(ran.status, 0, "{}", ran.err);
        }
    });
    let one = two.sync_on(&mut machine, &[], 0);
    assert_eq!((transcripts(&one).len(), number(&one, "tries")), (1, 2));
    assert_eq!(two.snapshots_on_remote("codex:1").len(), 2);
    assert_eq!(two.a.kept(), two.refs());
}

// REQ-LEDGER-005: the user accepted the history that was there when the command began, and no other one that comes later.
#[test]
fn what_is_accepted_is_one_history() {
    let two = Rc::new(Two::sharing("all", gits()[0].clone()));
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    two.a.did("codex:2", "two", 1, "HEAD");
    two.plant(None, &[link(7, 7, 0)]);
    let others = Rc::clone(&two);
    let mut machine = two.machine(&two.a);
    on_consent(&mut machine, move |count| {
        if count == 2 {
            others.plant(None, &[link(8, 8, 0)]);
        }
    });
    let one = two.sync_on(&mut machine, &["--accept"], 2);
    assert_eq!(ends(&one), as_ends("replaced", "not tried"));
    assert_eq!((sent(&one), two.records_on_remote().len()), ([0; 4], 1));
}

// REQ-STORE-006, REQ-SYNC-004: another command has the store at the moment of a push that needs the lock. The run starts again and
// waits for it then. The clone becomes a partial one just before the push, so only the transport knows that it needs the lock.
#[test]
fn a_push_that_finds_the_store_taken_is_made_again() {
    let two = Two::sharing("ledger", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    let at = |name: &str| two.a.dir.at(name);
    let (go, held, free) = (at("go"), at("held"), at("free"));
    let real_git = two.git.display();
    let wait = |path: &str| format!("while [ ! -e '{path}' ]; do sleep 0.02; done");
    // The second question whether the clone is partial is the one of the transport. The next look lets go of the lock.
    let script = format!(
        "case \"$*\" in *partialclone*) echo x >> '{asked}'; if [ $(wc -l < '{asked}') -eq {second} ]; then '{real_git}' config remote.origin.promisor true; : > '{go}'; {held}; fi;; *ls-remote*) [ -e '{go}' ] && : > '{free}';; esac\nexec '{real_git}' \"$@\"",
        asked = at("asked"),
        second = 2,
        held = wait(&held),
    );
    let program = at("bin/git");
    two.a.script(&program, &script);
    let lock = two.a.layout().lock();
    let code = two.a.code.clone();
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
            until(&free);
            host.unlock(&lock).unwrap();
        });
        let host = Counted::new(&two.a, std::path::Path::new(&program)).host();
        let ran = run_on(&["sync", "origin", "--json"], host);
        // Whatever came of it, nobody waits any more.
        fs::write(&go, "").unwrap();
        fs::write(&free, "").unwrap();
        ran
    });
    assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
    let one = about(&ran, "origin");
    assert_eq!((sent(&one), number(&one, "tries")), ([1, 1, 0, 0], 2));
    assert_eq!(two.refs().len(), 1);
}
