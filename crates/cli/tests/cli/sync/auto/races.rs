//! Another command fits between two steps. The expected outcome depends on the order, not a timer.

use super::*;
use crate::drain::{CODEX, CODEX_ID, codex};

// REQ-SYNC-008, REQ-LEDGER-004
// model: AutoSync.EveryPushIsFollowed
// model: AutoSync.EveryPushIsDecided
// model: AutoSync.OneAutomaticQuestion
// model: AutoSync.NothingWaitsWithoutAReason
// model: AutoSync.EverySignatureGoes
#[test]
fn every_push_is_followed_while_a_key_waits() {
    let gits = gits();
    for seed in 0..8 {
        let mut rng = Rng::new(seed);
        let (two, signer) = Two::signing("ledger", &gits[seed as usize % gits.len()]);
        let a = &two.a;
        enable(a);
        // All links are old. Each push makes a new one shareable without moving the local ledger.
        a.did("codex:1", "one", 1, "HEAD");
        let count = 1 + rng.below(3);
        let mut commits = Vec::new();
        for n in 0..count {
            commits.push(a.committed("pushed while waiting"));
            a.did(&format!("codex:{}", n + 2), "two", 1, "HEAD");
        }
        let hand = seed % 2 == 0;
        let mut steps = Vec::new();
        while steps.len() < commits.len() {
            let ran = rng.below(3) != 0;
            steps.push(ran);
        }
        let no = seed >= 6;
        println!("seed {seed}, hand {hand}, second runs {steps:?}, refuses {no}");
        over(a, 1);
        let updates = accepted(&two);
        let args = auto_args(&updates.as_slice()[0]);
        let command = if hand { &["sync", "origin"][..] } else { &args };
        let ran = signer.run_beside(Counted::new(a, &two.git).host(), command, |n| {
            // Each round sent the previous signature. A push alone is no reason to throw it away.
            assert_eq!(two.records_on_remote().len(), 2 * (n - 1));
            if let Some(id) = commits.get(n - 1) {
                proposing(&two, (n + 1) as u64, id);
                git(&a.code, &["push", "-q", "origin", &format!("{id}:main")]);
                if steps[n - 1] {
                    // Avoid a deadlock in the broken case where the second run asks the key too.
                    signer.answer(n + 1, Says::Yes);
                    automatic(&two);
                    fs::remove_file(signer.at(&format!("answers/{}", n + 1))).unwrap();
                    assert_eq!(signer.asked().len(), n);
                    assert!(a.logged().last().unwrap().contains("left-to-another"));
                    assert!(status(a).get("hasPushWaiting") == Some(&Json::Bool(true)));
                    assert!(a.run(&["status"]).out.contains("key"));
                }
            }
            if no && n == 1 { Says::No } else { Says::Yes }
        });
        if !hand {
            silent(&ran);
        }
        assert!(no_directory(a));
        if no {
            assert_eq!(a.error(), Some("unsigned"));
            assert_eq!(signer.asked().len(), 1);
            assert!(!a.queued().is_empty());
        } else {
            assert_eq!(signer.asked().len(), commits.len() + 1);
            assert_eq!(two.records_on_remote().len(), 2 * (commits.len() + 1));
            assert!(a.queued().is_empty());
            assert!(a.error().is_none());
            for commit in two.published() {
                two.is_signed_well(&signer, &commit);
            }
        }
    }
}

// REQ-SYNC-008
// model: AutoSync.ShownAsDoneIsDone
// model: AutoSync.EveryPushIsFollowed
#[test]
fn a_further_round_drains_what_the_push_just_queued() {
    let two = Rc::new(Two::sharing("ledger", gits()[0].clone()));
    let a = &two.a;
    enable(a);
    fs::create_dir_all(format!("{}/events", a.register())).unwrap();
    let new = a.commit(11, &["x"]);
    let transcript = a.place("c/one.jsonl", a.told(CODEX, &new));
    let mut machine = two.machine(a);
    machine.auto_log = true;
    machine.drains = true;
    let other = two.clone();
    let mut once = Some(new);
    // Between the drain and the first look, in a clone that signs nothing.
    machine.before_git = Some(Box::new(move |args| {
        if args.contains(&"ls-remote")
            && let Some(id) = once.take()
        {
            let a = &other.a;
            a.stop(1, &codex(CODEX_ID), &transcript);
            a.queue_commit(2, 11, &id);
            proposing(&other, 3, id.as_str());
            git(&a.code, &["push", "-q", "origin", "main"]);
        }
    }));
    let first = two.sync_on(&mut machine, &[], 0);
    assert_eq!(text(&first, "published"), "nothing to send");
    assert_eq!(two.records_on_remote().len(), 2);
    assert!(!a.queued().contains(&name(3)));
    assert_eq!(a.logged().len(), 1);
}

// REQ-SYNC-008, REQ-LEDGER-004
// model: AutoSync.OneAutomaticQuestion
// model: AutoSync.APersonIsNeverTurnedAway
#[test]
fn one_automatic_sync_asks_the_key_at_a_time() {
    for (remote, held, asked) in [
        ("origin", true, false),
        ("origin", false, true),
        ("other", true, true),
    ] {
        let (two, signer) = Two::signing("ledger", &gits()[0]);
        let a = &two.a;
        enable(a);
        a.did("codex:1", "one", 1, "HEAD");
        let dir = format!("{}/signing/123-4-5", a.register());
        fs::create_dir_all(&dir).unwrap();
        let file = fs::File::create(format!("{dir}/lock")).unwrap();
        if held {
            file.lock().unwrap();
        }
        fs::write(format!("{dir}/remote"), remote).unwrap();
        over(a, 1);
        automatic(&two);
        assert_eq!(signer.asked().len(), usize::from(asked), "{remote}, {held}");
        assert_eq!(a.queued().is_empty(), asked);
        if !asked {
            // A sync by hand never steps back.
            two.sync(a, &[], 0);
            assert_eq!(signer.asked().len(), 1);
            assert!(a.queued().is_empty());
        }
    }
}

// REQ-SYNC-005, REQ-LEDGER-004
// model: AutoSync.AnAutomaticSyncDoesNotAskAgain
#[test]
fn a_failure_or_a_change_of_auto_before_the_question_stops_it() {
    for change in ["refusal", "disabled", "commits"] {
        let (two, signer) = Two::signing("ledger", &gits()[0]);
        let two = Rc::new(two);
        let a = &two.a;
        enable(a);
        a.did("codex:1", "one", 1, "HEAD");
        let mut machine = two.machine(a);
        machine.auto_log = true;
        let beside = two.clone();
        let witness = Cell::new(false);
        machine.after_look = Some(Box::new(move || {
            if !witness.replace(true) {
                return;
            }
            match change {
                "refusal" => remember(&beside.a, Reason::Unsigned, RemoteRef::ledger()),
                "disabled" => {
                    git(&beside.a.code, &["config", "register.origin.auto", "false"]);
                }
                _ => {
                    git(
                        &beside.a.code,
                        &["config", "register.origin.commits", "elsewhere"],
                    );
                }
            }
        }));
        over(a, 1);
        silent(&run_on(
            &auto_args(&accepted(&two).as_slice()[0]),
            &mut machine,
        ));
        assert!(
            machine
                .git
                .iter()
                .filter(|cmd| cmd.contains("ls-remote"))
                .count()
                >= 2
        );
        assert!(signer.asked().is_empty());
        assert_eq!(a.error(), (change == "refusal").then_some("unsigned"));
        assert_eq!(a.queued(), [name(1)]);
    }
}

// REQ-SYNC-005
// model: AutoSync.ANoIsKept
#[test]
fn a_no_is_not_lost_to_another_run() {
    for end in ["complete", "refused", "taken", "missing"] {
        let two = Rc::new(Two::sharing("ledger", gits()[0].clone()));
        let a = &two.a;
        let mut machine = two.machine(a);
        let beside = two.clone();
        if end != "complete" {
            a.did("codex:1", "one", 1, "HEAD");
            if end == "missing" {
                two.sync(a, &[], 0);
                git(&two.remote, &["update-ref", "-d", LEDGER_REF]);
            }
        }
        if end == "refused" {
            two.hook("pre-receive", "exit 1");
        }
        machine.after_look = Some(Box::new(move || {
            remember(&beside.a, Reason::Unsigned, RemoteRef::ledger())
        }));
        let status = if matches!(end, "missing" | "refused") {
            2
        } else {
            0
        };
        two.sync_on(&mut machine, &[], status);
        assert_eq!(a.error(), Some("unsigned"), "{end}");
    }
}

// REQ-SYNC-005
// model: AutoSync.NoFailureIsStale
#[test]
fn a_failure_goes_with_the_success_that_disproves_it() {
    for reason in [
        Reason::Incomplete,
        Reason::Replaced,
        Reason::Missing,
        Reason::Invalid,
        Reason::Unsigned,
        Reason::Refused,
    ] {
        let (two, signer) = Two::signing("ledger", &gits()[0]);
        let two = Rc::new(two);
        let a = &two.a;
        a.did("codex:1", "one", 1, "HEAD");
        let mut machine = two.machine(a);
        let beside = two.clone();
        machine.after_look = Some(Box::new(move || {
            remember(&beside.a, reason, RemoteRef::ledger())
        }));
        signer.run_beside(&mut machine, &["sync", "origin"], |_| {
            assert_eq!(
                a.error(),
                (!reason.is_of_fetch()).then_some(reason.as_str())
            );
            Says::Yes
        });
        assert_eq!(a.error(), None, "{reason:?}");
        assert_eq!(two.records_on_remote().len(), 2);
    }
    let two = Rc::new(Two::sharing("ledger", gits()[0].clone()));
    two.a.did("codex:1", "one", 1, "HEAD");
    let mut machine = two.machine(&two.a);
    let beside = two.clone();
    machine.before_push = Some(Box::new(move || {
        let session = RemoteRef::session(key("codex:1").id()).unwrap();
        remember(&beside.a, Reason::Refused, session);
    }));
    two.sync_on(&mut machine, &[], 0);
    assert_eq!(
        two.a.error(),
        Some("refused"),
        "the ledger is a different ref"
    );
}

// REQ-SYNC-005
// model: AutoSync.NoFailureIsStale
#[test]
fn a_failure_is_written_once() {
    for end in ["refused", "unsigned", "missing"] {
        let (two, signer) = Two::signing("ledger", &gits()[0]);
        let a = &two.a;
        a.did("codex:1", "one", 1, "HEAD");
        match end {
            "missing" => {
                two.sync(a, &[], 0);
                git(&two.remote, &["update-ref", "-d", LEDGER_REF]);
            }
            "unsigned" => signer.says(Says::No),
            _ => two.hook("pre-receive", "exit 1"),
        }
        let mut machine = two.machine(a);
        let count = Rc::new(Cell::new(0));
        let seen = count.clone();
        let lock = a.layout().lock();
        machine.before_write = Some(Box::new(move |path| {
            if path.ends_with("/error") {
                assert!(!crate::is_free(&lock));
                seen.set(seen.get() + 1);
            }
        }));
        two.sync_on(&mut machine, &[], 2);
        assert_eq!(count.get(), 1, "{end}");
        assert_eq!(a.error(), Some(end));
    }
}
