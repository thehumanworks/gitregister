//! Two runs of one clone at once, each with a key that waits, and clones that are not like the others.

use std::thread;

use super::*;

/// Runs `sync` in the first clone at this many seconds after the other one, while the key of that waits, and gives what both say
/// of the remote. The second is answered first.
fn both(two: &Two, signer: &Signer, later: u64, says: [Says; 2]) -> [Ran; 2] {
    let arguments = ["sync", "origin", "--json"];
    let mut second = None;
    let first = signer.run_beside(&mut two.machine(&two.a), &arguments, |number| {
        if number == 1 {
            thread::scope(|scope| {
                let beside = scope.spawn(|| {
                    let mut machine = two.machine(&two.a);
                    machine.now += later * 1_000_000_000;
                    run_on(&arguments, &mut machine)
                });
                signer.wait_for(2);
                signer.answer(2, says[1]);
                second = Some(beside.join().unwrap());
            });
        }
        says[0]
    });
    [first, second.unwrap()]
}

// REQ-SYNC-005, model: Signing (WhatLandsIsWhole, OnlyTheKeysFailureIsRemembered): both ask for a signature, one of them lands, and the
// other finds that nothing is left to do. At the same second they make one commit, and later two of which one stays.
#[test]
fn two_runs_of_one_clone_publish_one_ledger() {
    for git_program in gits() {
        for later in [0, 1] {
            let (two, signer) = Two::signing("all", &git_program);
            two.a.did("codex:1", "one", 1, "HEAD");
            let [first, second] = both(&two, &signer, later, [Says::Yes, Says::Yes]);
            for ran in [&first, &second] {
                assert_eq!(ran.status, 0, "{} {}", ran.out, ran.err);
            }
            assert_eq!(text(&about(&second, "origin"), "published"), "done");
            assert_eq!((two.published().len(), signer.asked().len()), (1, 2));
            two.is_signed_well(&signer, &two.published()[0]);
            two.remote_is_whole();
            assert_eq!(two.a.kept(), two.refs());
            assert!(two.a.error().is_none() && no_directory(&two.a));
        }
    }
}

// REQ-SYNC-005, model: Signing (ANoIsHeeded, OnlyTheKeysFailureIsRemembered): the key says no to one of the two. What the other one
// publishes stays, and the note of the failure goes with the next run that finds everything done.
#[test]
fn a_no_to_one_of_two_runs_takes_nothing_from_the_other() {
    for git_program in gits() {
        for says in [[Says::No, Says::Yes], [Says::Yes, Says::No]] {
            let (two, signer) = Two::signing("ledger", &git_program);
            two.a.did("codex:1", "one", 1, "HEAD");
            let ran = both(&two, &signer, 1, says);
            for (ran, says) in ran.iter().zip(says) {
                let one = about(ran, "origin");
                let (status, published) = match says {
                    Says::Yes => (0, "done"),
                    _ => (2, "not signed"),
                };
                assert_eq!((ran.status, &*text(&one, "published")), (status, published));
            }
            two.is_signed_well(&signer, &two.published()[0]);
            assert_eq!(two.a.kept(), two.refs());
            // Whoever ends last says how the remote is.
            let last_said_no = says[0] == Says::No;
            assert_eq!(two.a.error(), last_said_no.then_some("unsigned"));
            two.sync(&two.a, &[], 0);
            assert_eq!((two.a.error(), signer.asked().len()), (None, 2));
        }
    }
}

// REQ-LEDGER-004: whether to sign and with what is the configuration of the worktree in which the command runs, as for a commit there.
#[test]
fn a_linked_worktree_signs_as_its_commits_are_signed() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        signer.unset("commit.gpgsign");
        signer.unset("user.signingkey");
        let linked = two.a.dir.at("linked");
        let code = two.a.code.as_str();
        git(code, &["config", "extensions.worktreeConfig", "true"]);
        git(code, &["worktree", "add", "-q", "--detach", &linked]);
        for (name, value) in [
            ("commit.gpgsign", "true"),
            ("user.signingkey", &signer.at("key")),
        ] {
            git(&linked, &["config", "--worktree", name, value]);
        }
        for (session, of, count) in [("1", code, 0), ("2", &linked, 1), ("3", code, 1)] {
            two.a.did(&format!("codex:{session}"), "one", 1, "HEAD");
            let mut counted = Counted::new(&two.a, &two.git);
            counted.code = of.to_string();
            let one = two.sync_on(&mut Disturbed::on(counted.host()), &[], 0);
            assert_eq!(text(&one, "published"), "done", "{of}");
            assert_eq!(signer.asked().len(), count, "{of}");
        }
        let published = two.published();
        assert_eq!(published.len(), 3);
        two.is_signed_well(&signer, &published[1]);
        assert!(no_directory(&two.a));
    }
}

// REQ-LEDGER-004, REQ-NFR-004: the user's Git signs in a clone that has not all commits, or not all files, and asks nobody for them.
#[test]
fn a_clone_without_all_objects_signs() {
    for (at, git_program) in gits().into_iter().enumerate() {
        for is_shallow in [false, true] {
            // An old Git cannot tell in a partial clone what is published, so nothing is sent from there.
            if at > 0 && !is_shallow {
                continue;
            }
            let mut two = Two::new(git_program.clone());
            let mut clone = two.partial();
            if is_shallow {
                two.a.committed("another");
                git(&two.a.code, &["push", "-q", "origin", "main"]);
                clone.code = clone.dir.at("shallow");
                let url = format!("file://{}", two.remote);
                git("/", &["clone", "-q", "--depth=1", &url, &clone.code]);
                real(&clone.code).ensure_store().unwrap();
            }
            // The remote is in the directory of the one that was there before.
            let before = std::mem::replace(&mut two.a, clone);
            two.a.ok(&["share", "origin", "all"]);
            let signer = Signer::of(&two.a);
            two.a.did("codex:1", "one", 1, "HEAD");
            let one = two.sync(&two.a, &[], 0);
            assert_eq!(text(&one, "published"), "done");
            assert_eq!(signer.asked().len(), 1);
            two.is_signed_well(&signer, &two.published()[0]);
            two.remote_is_whole();
            drop(before);
        }
    }
}
