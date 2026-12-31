//! Others who push meanwhile, and a remote that refuses (ARCHITECTURE section 5.5, steps 6 and 7).

use std::cell::Cell;
use std::rc::Rc;

use super::*;
use crate::make::link;

/// How often the consent was read. The gate reads it at the start of each try and before each push.
pub(super) fn on_consent(machine: &mut Disturbed, mut does: impl FnMut(usize) + 'static) {
    let count = Cell::new(0);
    machine.after_read = Some(Box::new(move |path| {
        if path.ends_with("/consent") {
            count.set(count.get() + 1);
            does(count.get());
        }
    }));
}

/// Does something once, after a file with this name was read and the consent `consents` times before.
pub(super) fn after_reading(
    machine: &mut Disturbed,
    consents: usize,
    name: &'static str,
    does: impl FnOnce() + 'static,
) {
    let (mut count, mut does) = (0, Some(does));
    machine.after_read = Some(Box::new(move |path| {
        count += usize::from(path.ends_with("/consent"));
        if path.ends_with(name)
            && count == consents
            && let Some(does) = does.take()
        {
            does();
        }
    }));
}

// REQ-SYNC-004, REQ-LEDGER-002: a remote that moved between the look and the push is looked at again, and both sets are there.
#[test]
fn a_push_that_somebody_was_faster_with_is_made_again() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.b.did("codex:2", "two", 1, "HEAD");
        let b = two.b.code.clone();
        let mut machine = two.machine(&two.a);
        on_consent(&mut machine, move |count| {
            if count == 2 {
                let ran = run_on(&["sync", "origin"], &mut Disturbed::new(&b));
                assert_eq!(ran.status, 0, "{}", ran.err);
            }
        });
        let one = two.sync_on(&mut machine, &[], 0);
        assert_eq!(
            (ends(&one), number(&one, "tries")),
            (as_ends("merged", "done"), 2)
        );
        assert_eq!(sent(&one), [1, 1, 0, 0]);
        assert_eq!((two.records_on_remote().len(), two.refs().len()), (4, 3));
        two.sync(&two.b, &[], 0);
        assert_eq!(ledger_of(&two.a), ledger_of(&two.b));
    }
}

// REQ-SYNC-004: a remote that never stands still is given up after five tries, and nothing is remembered about it.
#[test]
fn a_remote_that_keeps_moving_is_given_up() {
    let two = Rc::new(Two::sharing("ledger", gits()[0].clone()));
    two.a.did("codex:1", "one", 1, "HEAD");
    let mut machine = two.machine(&two.a);
    let others = Rc::clone(&two);
    let mut last = None;
    let mut records = Vec::new();
    on_consent(&mut machine, move |count| {
        if count % 2 == 0 {
            records.push(link(count as u64, 9, 0));
            last = Some(others.plant(last.as_ref(), &records));
        }
    });
    let one = two.sync_on(&mut machine, &[], 2);
    assert_eq!(
        (text(&one, "published"), number(&one, "tries")),
        ("kept moving".into(), 5)
    );
    assert_eq!((sent(&one), two.a.error()), ([0; 4], None));
    let error = text(&one, "error");
    assert!(
        error.contains("ledger of this clone") && error.contains("remote"),
        "{error}"
    );
    assert_eq!(number(one.get("arrived").unwrap(), "links"), 4);
    // Nobody pushes any more.
    let one = two.sync(&two.a, &[], 0);
    assert_eq!((sent(&one), number(&one, "tries")), ([1, 1, 0, 0], 1));
}

// REQ-SYNC-004, REQ-SYNC-005: a refusal is tried once more, then remembered and said once. A run by hand tries again.
#[test]
fn a_refusal_is_remembered() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.hook("pre-receive", "echo x >> ../tries.txt 2>/dev/null || echo x >> tries.txt\necho 'not for you' >&2\nexit 1");
        for _ in 0..2 {
            let mut machine = two.machine(&two.a);
            let ran = run_on(&["sync", "origin"], &mut machine);
            assert_eq!(ran.status, 2);
            assert_eq!(ran.err.lines().count(), 1, "{}", ran.err);
            assert_eq!(ran.out.matches("not for you").count(), 1, "{}", ran.out);
            let pushes = machine.git.iter().filter(|line| line.contains(" push "));
            assert_eq!(pushes.count(), 2);
            assert_eq!((two.a.error(), two.refs()), (Some("refused"), vec![]));
        }
        let one = two.sync(&two.a, &[], 2);
        assert_eq!(ends(&one), as_ends("no ledger", "refused"));
        assert_eq!(sent(&one), [0; 4]);
        fs::remove_file(format!("{}/hooks/pre-receive", two.remote)).unwrap();
        let one = two.sync(&two.a, &[], 0);
        assert_eq!(
            (text(&one, "published"), two.a.error()),
            ("done".into(), None)
        );
    }
}

// REQ-SYNC-005: a transcript that is refused says so, and the ledger stays sent.
#[test]
fn a_refused_transcript_does_not_take_the_ledger_back() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.hook(
        "update",
        "case \"$1\" in refs/register/sessions/*) exit 1;; esac",
    );
    let one = two.sync(&two.a, &[], 2);
    assert_eq!(text(&one, "published"), "refused");
    assert_eq!((sent(&one), transcripts(&one).len()), ([1, 1, 0, 0], 0));
    assert!(text(&one, "error").contains("the transcripts of codex:1"));
    assert_eq!((two.refs().len(), two.a.kept()), (1, two.refs()));
    let bytes = fs::read(two.a.error_path()).unwrap();
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains(&session_name("codex:1"))
    );
    fs::remove_file(format!("{}/hooks/update", two.remote)).unwrap();
    let one = two.sync(&two.a, &[], 0);
    assert_eq!((sent(&one), transcripts(&one).len()), ([0; 4], 1));
}

// REQ-SYNC-005: a remote can refuse for a moment, and nobody hears of it.
#[test]
fn a_refusal_of_a_moment_is_not_said() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.a.did("codex:2", "two", 1, "HEAD");
    // Each ref is refused the first time.
    two.hook("update", "seen=\"$GIT_DIR/seen-$(echo \"$1\" | tr / _)\"; [ -e \"$seen\" ] || { : > \"$seen\"; echo later >&2; exit 1; }");
    let ran = two.run(&two.a, &["sync", "origin"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(!ran.out.contains("later"), "{}", ran.out);
    assert_eq!((two.refs().len(), two.a.error()), (3, None));
}

// REQ-SYNC-005: a second run with nothing new starts no push.
#[test]
fn a_second_run_pushes_nothing() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        let mut machine = two.machine(&two.a);
        let one = two.sync_on(&mut machine, &[], 0);
        assert_eq!(ends(&one), as_ends("unchanged", "nothing to send"));
        assert!(
            machine.git.iter().all(|line| !line.contains(" push ")),
            "{:#?}",
            machine.git
        );
        println!("{} commands of Git\n{:#?}", machine.git.len(), machine.git);
    }
}

// REQ-SYNC-005, REQ-SYNC-001, REQ-PRIV-004: what the user takes back while the command runs is not sent. The run starts again
// from what holds now.
#[test]
fn what_the_user_decides_meanwhile_holds() {
    let decides = |arguments: &'static [&'static str], at: usize| {
        let two = Two::sharing("all", gits()[0].clone());
        two.a.did("codex:1", "one", 1, "HEAD");
        let a = two.a.code.clone();
        let mut machine = two.machine(&two.a);
        on_consent(&mut machine, move |count| {
            if count == at {
                let ran = run_on(arguments, real(&a));
                assert_eq!(ran.status, 0, "{}", ran.err);
            }
        });
        let ran = run_on(&["sync", "origin", "--json"], &mut machine);
        (about(&ran, "origin"), two)
    };
    // After the push of the ledger was allowed, and before that of the transcript.
    let (one, two) = decides(&["share", "origin", "ledger"], 2);
    assert_eq!((sent(&one), transcripts(&one).len()), ([1, 1, 0, 0], 0));
    assert_eq!(
        (text(&one, "level"), number(&one, "tries")),
        ("ledger".into(), 2)
    );
    assert_eq!((two.refs().len(), two.a.error()), (1, None));
    let (one, two) = decides(&["private", "codex:1"], 2);
    assert_eq!((sent(&one), two.refs()), ([0; 4], vec![]));
    assert_eq!(held(&one), ["record private", "session private"]);
    // Before anything was looked at.
    let (one, two) = decides(&["share", "origin", "none"], 1);
    assert_eq!(text(&one, "published"), "not shared");
    assert!(two.refs().is_empty());
}

// REQ-SYNC-005: what the remote took counts, also when the rest is not pushed again.
#[test]
fn what_was_taken_counts_when_the_rest_is_stopped() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.a.did("codex:2", "two", 1, "HEAD");
    two.hook(
        "update",
        &format!("[ \"$1\" != {} ]", session_name("codex:2")),
    );
    let a = two.a.code.clone();
    let mut machine = two.machine(&two.a);
    on_consent(&mut machine, move |count| {
        // The push of both transcripts was allowed.
        if count == 3 {
            let ran = run_on(&["share", "origin", "ledger"], &mut Disturbed::new(&a));
            assert_eq!(ran.status, 0, "{}", ran.err);
        }
    });
    let one = two.sync_on(&mut machine, &[], 0);
    assert_eq!(
        (transcripts(&one), number(&one, "tries")),
        (vec!["codex:1".into()], 2)
    );
    assert_eq!((two.a.kept(), two.refs().len()), (two.refs(), 2));
}

// REQ-SYNC-005: the marker that a push left is over when a run finished with the remote, and not before.
#[test]
fn the_marker_of_a_push_goes_when_the_remote_is_done() {
    let two = Two::sharing("all", gits()[0].clone());
    two.sync(&two.a, &[], 0);
    let marker = format!("{}/state/remotes/origin/pushed", two.a.register());
    let is_there = || fs::exists(&marker).unwrap();
    fs::write(&marker, "x").unwrap();
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &["--dry-run"], 0);
    two.hook("pre-receive", "exit 1");
    two.sync(&two.a, &[], 2);
    assert!(is_there());
    fs::remove_file(format!("{}/hooks/pre-receive", two.remote)).unwrap();
    two.sync(&two.a, &[], 0);
    assert!(!is_there());
}

// REQ-SYNC-005, REQ-STORE-007: the remote took the ledger, and this clone could not note it. That is said, and the next run
// completes it.
#[test]
fn a_pushed_ledger_that_cannot_be_noted_here_is_said() {
    let two = Two::sharing("ledger", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    let kept = format!("{}/refs/register/remotes/origin", two.a.store());
    // Git writes no ref where a directory with something in it is. A lock file that was left would be cleared away.
    let script = format!("mkdir -p '{kept}/ledger' && : > '{kept}/ledger/x'");
    two.hook("post-receive", &script);
    let one = two.sync(&two.a, &[], 2);
    assert_ne!(text(&one, "published"), "done");
    assert!(!text(&one, "error").is_empty());
    // The records are there, and they are counted.
    assert_eq!((sent(&one), two.refs().len()), ([1, 1, 0, 0], 1));
    assert!(two.a.kept().is_empty());
    fs::remove_dir_all(format!("{kept}/ledger")).unwrap();
    fs::remove_file(format!("{}/hooks/post-receive", two.remote)).unwrap();
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(ends(&one), as_ends("merged", "nothing to send"));
    assert_eq!(two.a.kept(), two.refs());
}
