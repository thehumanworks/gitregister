//! ARCHITECTURE §9.1, "On demand", "Signing" and "Automatic sync": a transcript that is somewhere else, whose name a published
//! commit carries, and what a push starts. Written from the specification before the options existed (packet M4-6b).
//!
//! Keys are made by the tests, in the format of ssh, which stands here for every kind of signature that Git makes. "List
//! <n>" names an entry of `docs/plan/reports/M4-6b-e2e-deletion.md`.
//!
//! Every test runs a second time with the Git named by `GITREGISTER_TEST_OLD_GIT`.

use e2e::removal::{
    Signer, has_signature, log_lines, login_once, password_window, push_to_the_end,
    push_to_the_end_with, refs_of, signing_program, standing, unfinished,
};
use e2e::scene::{
    Gate, Scene, Session, about, credential_helper, document, guard, let_in, lines, links,
    login_transport, pairs, quiet, refuse, share, shared_refs, ssh_program, ssh_stand_in, ssh_url,
    state, sync, sync_well, wait_until, why,
};
use e2e::transport::{LEDGER, script, take_log, with_each_git};
use e2e::{Files, Format, Json, Repo, Run, Store, text};

// ------------------------------------------------------------------------------------------- the helpers on their own

#[test]
fn scene_a_key_of_the_test_signs_what_git_accepts() {
    // REQ-LEDGER-004: a test that takes every commit for a signed one would show nothing.
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, signer) = (&scene.a, Signer::new(&scene, "ada"));
        let stranger = Signer::new(&scene, "stranger");
        signer.set(a);
        let log = signing_program(&scene, a, true);
        a.git(&["config", "commit.gpgsign", "true"]);
        let commit = scene.push_commit(a, "signed");
        assert_eq!(lines(&log), 1);
        assert!(signer.signed(&scene.remote, &commit));
        assert!(!stranger.signed(&scene.remote, &commit));
        a.git(&["config", "commit.gpgsign", "false"]);
        let commit = scene.push_commit(a, "unsigned");
        assert!(!signer.signed(&scene.remote, &commit));
        signing_program(&scene, a, false);
        let run = a.git_run(&["commit", "-q", "-S", "--allow-empty", "-m", "x"]);
        assert_ne!(run.status, Some(0));
    });
}

#[test]
fn scene_a_push_is_waited_for_until_all_that_it_started_has_ended() {
    // REQ-SYNC-008: a test that looks too early would find that a rejected push publishes nothing, whatever happens later.
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        let done = scene.sandbox.path("done");
        // The background waits for the Git that pushes, as gitregister's does. It gives up after ten seconds.
        script(
            &a.common_dir().join("hooks/pre-push"),
            &format!(
                "git=$PPID\n(n=0; while kill -0 $git && [ $n -lt 200 ]; do sleep 0.05; n=$((n+1)); done; : > '{}') \
                 </dev/null >/dev/null 2>&1 &\n",
                text(&done)
            ),
        );
        scene.commit(a, "one");
        let (status, printed) = push_to_the_end(a, &["origin", "main"]);
        assert_eq!((status, printed.as_str()), (0, ""));
        assert!(done.exists(), "the background still runs");
        let (status, printed) = push_to_the_end(a, &["nowhere", "main"]);
        assert_ne!(status, 0);
        assert!(printed.contains("nowhere"));
    });
}

// ------------------------------------------------------------------------------------------ a transcript on demand

/// Checks that a transcript cannot be printed, and gives back the sentence that says why.
#[track_caller]
fn not_printed(repo: &Repo, args: &[&str]) -> String {
    let run = quiet(repo, args);
    run.refused(2);
    let said = document(repo, args, 2);
    assert_eq!(said.at("transcript.state").text(), "not here", "{said:?}");
    assert!(!said.at("error").text().is_empty());
    run.err()
}

// REQ-SYNC-007, REQ-PRIV-001, REQ-STORE-004: a reader would find a wall where the transcript is one command away, or a query
// would go to the network without being asked. (Scenario 9.)
#[test]
fn a_transcript_is_fetched_when_it_is_asked_for() {
    with_each_git(|git| {
        for format in [Format::Sha1, Format::Sha256] {
            let scene = Scene::with(git, format, "remote.git");
            let (a, b) = (&scene.a, &scene.b);
            let log = ssh_stand_in(&scene.sandbox);
            scene.set_url(&ssh_url(&scene.remote));
            let session = scene.linked(a, "run_1", &a.head());
            let other = scene.linked(a, "run_2", &a.head());
            share(a, "all");
            sync_well(a);
            quiet(b, &["fetch", "origin"]).ok();
            assert!(!take_log(&log).is_empty(), "the network was not used");

            let read = ["transcript", session.key.as_str()];
            let fetch = ["transcript", session.key.as_str(), "--fetch"];
            assert!(not_printed(b, &read).contains("--fetch"));
            for query in [&["show", "HEAD"][..], &["sessions"], &["status"]] {
                quiet(b, query).ok().hides(&session.title);
            }
            assert_eq!(lines(&log), 0, "a query used the network");

            let run = quiet(b, &fetch);
            run.ok().says(&session.title).says(&session.answer);
            run.hides(&session.secret);
            assert!(lines(&log) > 0);
            take_log(&log);
            // Kept as what the remote holds, and not as this clone's own.
            assert_eq!(refs_of(&b.store(), &session), [session.name_at("origin")]);
            assert!(refs_of(&b.store(), &other).is_empty(), "one at a time");
            assert!(b.store().find(&other.title).is_empty());
            b.store().assert_sound();

            // From now on it is here, for every query, and nobody has to be asked.
            quiet(b, &read).ok().says(&session.title);
            quiet(b, &fetch).ok().says(&session.title);
            let shown = document(b, &["show", "HEAD"], 0);
            let sessions = shown.at("commits.0.sessions").items();
            for (key, expected) in [(&session.key, "here"), (&other.key, "not here")] {
                let session = sessions.iter().find(|s| s.at("key").text() == *key);
                let state = session.expect("a session").at("transcript.state");
                assert_eq!(state.text(), expected);
            }
            assert_eq!(lines(&log), 0, "the network was used again (list 50)");
        }
    });
}

// REQ-SYNC-007, REQ-INST-005: "not here" for four different reasons would leave the reader without a next step. (Scenario 9.)
#[test]
fn a_transcript_that_no_remote_gives_is_said_with_the_reason() {
    with_each_git(|git| {
        for case in ["ledger only", "unreachable", "not enabled"] {
            let scene = Scene::new(git);
            let (a, b) = (&scene.a, &scene.b);
            let log = ssh_stand_in(&scene.sandbox);
            scene.set_url(&ssh_url(&scene.remote));
            let session = scene.linked(a, "run_1", &a.head());
            let level = if case == "ledger only" {
                "ledger"
            } else {
                "all"
            };
            share(a, level);
            sync_well(a);
            quiet(b, &["fetch", "origin"]).ok();
            match case {
                "unreachable" => {
                    let elsewhere = scene.sandbox.path("elsewhere");
                    std::fs::rename(&scene.remote.dir, elsewhere).unwrap();
                }
                "not enabled" => {
                    b.git(&["config", "register.origin.fetch", "false"]);
                    // Known without `register.origin.fetch` too, which `share` and `fetch` set.
                    assert!(state(b, "origin", "trusted").is_some());
                }
                _ => {}
            }
            take_log(&log);
            let before = b.store().refs();
            let said = not_printed(b, &["transcript", &session.key, "--fetch"]);
            if case == "not enabled" {
                assert_eq!(lines(&log), 0, "a remote that nobody enabled was asked");
            } else {
                assert!(said.contains("origin"), "{case}: {said}");
                assert!(lines(&log) > 0);
            }
            assert_eq!(b.store().refs(), before);
        }
    });
}

// REQ-SYNC-007, REQ-SYNC-001: what somebody fetched to read would go to a remote that its author never chose. (Scenario 10.)
#[test]
fn what_was_fetched_to_be_read_is_never_sent_on() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "all");
        sync_well(a);
        quiet(b, &["fetch", "origin"]).ok();
        quiet(b, &["transcript", &session.key, "--fetch"]).ok();

        let own = scene.linked(b, "run_2", &b.head());
        let other = Store::of_remote(&scene.add_remote(b, "other"));
        b.git(&["push", "-q", "other", "main"]);
        quiet(b, &["share", "other", "all"]).ok();
        for args in [&["sync", "other", "--dry-run"][..], &["sync", "other"]] {
            let result = about(&document(b, args, 0), "other");
            let sent: Vec<&str> = result
                .at("transcripts")
                .items()
                .iter()
                .map(|transcript| transcript.at("session.key").text())
                .collect();
            assert_eq!(sent, [own.key.as_str()], "{args:?}");
        }
        own.is_on(&other);
        session.is_not_on(&other);
        // What the ledger says about it is no transcript, and goes with the union.
        let head = b.head();
        assert_eq!(links(&other), pairs(&[(&head, &session), (&head, &own)]));
        // It is still here to be read.
        quiet(b, &["transcript", &session.key])
            .ok()
            .says(&session.title);
    });
}

/// The files of a session's tree, and the time that its commit has.
fn tree_of(store: &Store, session: &Session) -> (Files, u64) {
    let commit = store.refs()[&session.name_of_ref()].clone();
    let ended = store.snapshot(&session.key).manifest.at("ended").number();
    (store.files(&commit), ended)
}

// REQ-SYNC-007, REQ-NFR-008, REQ-LEDGER-005: whoever can write to the remote would put words into somebody's mouth, or have
// the reader keep what no ledger knows. (Scenario 11.)
#[test]
fn a_tree_that_does_not_match_the_ledger_is_refused() {
    with_each_git(|git| {
        for case in ["another transcript", "no entry", "one file too many"] {
            let scene = Scene::new(git);
            let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
            let session = scene.linked(a, "run_1", &a.head());
            let other = scene.add_remote(a, "other");
            b.git(&["remote", "add", "other", text(&other.dir)]);
            a.git(&["push", "-q", "other", "main"]);
            for remote in ["origin", "other"] {
                quiet(a, &["share", remote, "all"]).ok();
            }
            quiet(a, &["sync"]).ok();
            quiet(b, &["fetch", "origin"]).ok();

            let (mut files, mut ended) = tree_of(&shared, &session);
            match case {
                "another transcript" => {
                    for (path, bytes) in &mut files {
                        if path.ends_with("/transcript") {
                            let words = String::from_utf8(bytes.clone()).unwrap();
                            *bytes = words.replace(&session.answer, "forged").into_bytes();
                        }
                    }
                }
                "no entry" => {
                    session.grown("forged").import(&scene.sandbox, a);
                    (files, ended) = tree_of(&a.store(), &session);
                }
                _ => drop(files.insert("notes.txt".to_string(), b"forged".to_vec())),
            }
            shared.write_session(&session.key, &files, ended);
            assert!(!shared.find("forged").is_empty());

            let fetch = ["transcript", session.key.as_str(), "--fetch"];
            let said = not_printed(b, &fetch);
            assert!(said.contains("origin"), "{case}: {said}");
            assert!(!said.contains("forged"), "{case}");
            assert!(refs_of(&b.store(), &session).is_empty(), "{case}");
            // No redaction of this clone has seen it: no object stays either, loose or packed (list 54).
            let places = b.store().find("forged");
            assert!(places.is_empty(), "{case}: kept in {places:?}");
            not_printed(b, &["transcript", &session.key]);

            // The next remote has the one that the ledger describes.
            quiet(b, &["fetch", "other"]).ok();
            quiet(b, &fetch).ok().says(&session.answer).hides("forged");
            assert_eq!(refs_of(&b.store(), &session), [session.name_at("other")]);
            assert!(b.store().find("forged").is_empty(), "{case}");
            b.store().assert_sound();
        }
    });
}

// REQ-PRIV-002, REQ-SYNC-007: the copy that somebody fetched to read would outlive the deletion. (Scenario 11.)
#[test]
fn a_purge_reaches_a_transcript_that_was_fetched_to_be_read() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "all");
        sync_well(a);
        quiet(b, &["fetch", "origin"]).ok();
        let fetch = ["transcript", session.key.as_str(), "--fetch"];
        quiet(b, &fetch).ok().says(&session.title);
        quiet(a, &["purge", &session.key]).ok();
        let result = sync_well(b);
        assert_eq!(result.at("arrived.removedHere").number(), 1);
        assert!(refs_of(&b.store(), &session).is_empty());
        for mark in session.marks() {
            assert!(b.store().find(mark).is_empty());
        }
        let run = quiet(b, &fetch);
        run.refused(2).hides(&session.title);
        let said = document(b, &fetch, 2);
        assert_eq!(said.at("transcript.state").text(), "purged");
    });
}

// ----------------------------------------------------------------------------------------------------------- signing

// REQ-LEDGER-004: a project that asks for signatures would get records that anybody could have written; or gitregister would
// sign where its user said no. (Scenario 12.)
#[test]
fn a_published_commit_is_signed_when_it_must_be() {
    with_each_git(|git| {
        for (ours, gits, expected) in [
            (Some("true"), None, true),
            (None, Some("true"), true),
            (Some("false"), Some("true"), false),
            (None, None, false),
        ] {
            let scene = Scene::with(git, Format::Sha256, "remote.git");
            let (a, shared) = (&scene.a, scene.shared());
            let signer = Signer::new(&scene, "ada");
            signer.set(a);
            let log = signing_program(&scene, a, true);
            for (name, value) in [("register.sign", ours), ("commit.gpgsign", gits)] {
                if let Some(value) = value {
                    a.git(&["config", name, value]);
                }
            }
            for name in ["run_1", "run_2"] {
                let session = scene.linked(a, name, &a.head());
                quiet(a, &["drain"]).ok();
                quiet(a, &["show", "HEAD"]).ok();
                assert_eq!(lines(&log), 0, "a local command signs");
                share(a, "all");
                let result = sync_well(a);
                assert_eq!(result.at("published").text(), "done");
                // One commit is signed: not the transcript's, which is the same on every machine, and no merge.
                assert_eq!(lines(&log), usize::from(expected));
                take_log(&log);
                let refs = shared.refs();
                let commit = &refs[LEDGER];
                assert_eq!(has_signature(&shared, commit), expected);
                assert_eq!(signer.signed(&scene.remote, commit), expected);
                assert!(!has_signature(&shared, &refs[&session.name_of_ref()]));
                let who = "gitregister <gitregister@localhost>";
                let format = "--format=%an <%ae>%n%cn <%ce>";
                let people = shared.git(&["log", "-1", format, commit]);
                assert_eq!(people.lines().collect::<Vec<_>>(), [who, who]);
                session.is_on(&shared);
            }
            shared.assert_sound();
        }
    });
}

// REQ-LEDGER-004, REQ-SYNC-005, REQ-SYNC-008: records would go out unsigned because a key was not there, or every push ask
// for it again. (Scenario 12.)
#[test]
fn nothing_is_published_when_signing_fails() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        installed(a);
        let signer = Signer::new(&scene, "ada");
        signer.set(a);
        let log = signing_program(&scene, a, false);
        a.git(&["config", "register.sign", "true"]);
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "all");
        let before = shared.refs();
        for _ in 0..2 {
            // By hand it is tried again each time.
            let all = document(a, &["sync", "origin"], 2);
            assert_eq!(about(&all, "origin").at("published").text(), "not signed");
            why(&all, "origin");
            assert!(lines(&log) > 0);
            take_log(&log);
            assert_eq!(shared.refs(), before);
        }
        let error = state(a, "origin", "error").expect("the error is remembered");
        assert_eq!(error.at("kind").text(), "unsigned");
        assert_eq!(standing(a, "origin").at("error.kind").text(), "unsigned");

        a.git(&["config", "register.origin.auto", "true"]);
        scene.commit(a, "more");
        let (status, printed) = push_to_the_end(a, &["origin", "main"]);
        assert_eq!((status, printed.as_str()), (0, ""));
        assert_eq!(lines(&log), 0, "the automatic sync tried again");
        assert_eq!(shared_refs(&shared), Vec::<String>::new());

        signing_program(&scene, a, true);
        assert_eq!(sync_well(a).at("published").text(), "done");
        assert!(signer.signed(&scene.remote, &shared.refs()[LEDGER]));
        session.is_on(&shared);
        assert!(state(a, "origin", "error").is_none());
    });
}

// REQ-LEDGER-004, REQ-SYNC-008: where signatures are required nothing would ever be published after a push, or a commit without
// one, or the user's key be asked for at every push. (List 51.)
#[test]
fn the_automatic_sync_signs_and_gives_up_after_one_failure() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let (session, _) = automatic(&scene);
        let signer = Signer::new(&scene, "ada");
        signer.set(a);
        a.git(&["config", "register.sign", "true"]);
        let log = signing_program(&scene, a, true);
        assert_eq!(push_to_the_end(a, &["origin", "main"]), silent());
        wait_until("the transcript on the remote", || {
            shared.refs().contains_key(&session.name_of_ref())
        });
        assert!(signer.signed(&scene.remote, &shared.refs()[LEDGER]));
        assert_eq!(lines(&log), 1);
        take_log(&log);

        signing_program(&scene, a, false);
        let commit = scene.commit(a, "two");
        let next = scene.linked(a, "run_2", &commit);
        let ours = || {
            let mut refs = shared.refs();
            refs.retain(|name, _| name.starts_with("refs/register/"));
            refs
        };
        let before = ours();
        assert_eq!(push_to_the_end(a, &["origin", "main"]), silent());
        wait_until("the failure", || state(a, "origin", "error").is_some());
        assert_eq!(standing(a, "origin").at("error.kind").text(), "unsigned");
        assert_eq!(ours(), before);
        assert!(lines(&log) > 0);
        take_log(&log);
        scene.commit(a, "three");
        assert_eq!(push_to_the_end(a, &["origin", "main"]), silent());
        assert_eq!(lines(&log), 0, "tried again");
        assert_eq!(ours(), before);

        signing_program(&scene, a, true);
        sync_well(a);
        next.is_on(&shared);
        assert!(signer.signed(&scene.remote, &shared.refs()[LEDGER]));
    });
}

/// The word of `verify` about the signatures.
#[track_caller]
fn signatures(run: &Run) -> &'static str {
    let out = run.out().to_lowercase();
    let line = out
        .lines()
        .find(|line| line.contains("signatures"))
        .unwrap_or_else(|| panic!("no line about signatures\n{}", run.describe()));
    ["not checked", "fail", "pass"]
        .into_iter()
        .find(|word| line.contains(word))
        .unwrap_or_else(|| panic!("no result: {line}"))
}

// REQ-LEDGER-004, REQ-LEDGER-003: somebody without a key would add records, and `verify` would call the ledger good.
// (Scenario 13.)
#[test]
fn verify_names_a_published_commit_that_is_not_signed() {
    with_each_git(|git| {
        for by in ["nobody", "a stranger"] {
            let scene = Scene::new(git);
            let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
            let signer = Signer::new(&scene, "ada");
            signer.set(a);
            a.git(&["config", "register.sign", "true"]);
            share(a, "ledger");
            for name in ["run_1", "run_2"] {
                scene.linked(a, name, &a.head());
                sync_well(a);
            }
            quiet(b, &["fetch", "origin"]).ok();
            signer.set(b);
            // Nobody asks for signatures here.
            let run = quiet(b, &["verify", "--full"]);
            assert_eq!(signatures(run.ok()), "not checked");
            let run = quiet(b, &["verify", "--full", "--require-signed"]);
            assert_eq!(signatures(run.ok()), "pass");
            b.git(&["config", "register.sign", "true"]);
            let run = quiet(b, &["verify", "--full"]);
            assert_eq!(signatures(run.ok()), "pass");

            if by == "nobody" {
                a.git(&["config", "register.sign", "false"]);
            } else {
                Signer::new(&scene, "stranger").set(a);
            }
            scene.linked(a, "run_3", &a.head());
            sync_well(a);
            let bad = shared.refs()[LEDGER].clone();
            quiet(b, &["fetch", "origin"]).ok();
            // The commit is new since the last check, so a plain one finds it.
            for args in [&["verify"][..], &["verify", "--full"]] {
                let run = quiet(b, args);
                run.status(1).says(&bad[..12]).says("origin");
                run.hides("ada@example.com").hides("stranger");
                assert_eq!(signatures(&run), "fail");
            }
            b.git(&["config", "--unset", "register.sign"]);
            assert_eq!(
                signatures(quiet(b, &["verify", "--full"]).ok()),
                "not checked"
            );
            let run = quiet(b, &["verify", "--full", "--require-signed"]);
            run.status(1).says(&bad[..12]);
        }
    });
}

// REQ-LEDGER-004, REQ-LEDGER-003: the first commit of a ledger has no parent, and whoever made the ledger could go unnoticed.
// (Scenario 13; DECISIONS D54.)
#[test]
fn verify_looks_at_the_first_published_commit_too() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
        scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        sync_well(a);
        let first = shared.refs()[LEDGER].clone();
        let signer = Signer::new(&scene, "ada");
        signer.set(a);
        signer.set(b);
        a.git(&["config", "register.sign", "true"]);
        scene.linked(a, "run_2", &a.head());
        sync_well(a);
        let second = shared.refs()[LEDGER].clone();
        assert!(signer.signed(&scene.remote, &second));
        quiet(b, &["fetch", "origin"]).ok();
        let run = quiet(b, &["verify", "--full", "--require-signed"]);
        run.status(1).says(&first[..12]).hides(&second[..12]);
        assert_eq!(signatures(&run), "fail");
    });
}

// --------------------------------------------------------------------------------------------------- the automatic sync

/// What a push gives back that works and says nothing.
fn silent() -> (i32, String) {
    (0, String::new())
}

/// Installs the Git hooks.
#[track_caller]
fn installed(repo: &Repo) {
    repo.register(&["init", "--no-agents"]).ok();
}

/// A clone with hooks that shares with `origin`, each push to it followed by a sync, and a session that is linked to a commit
/// that nobody has pushed.
#[track_caller]
fn automatic(scene: &Scene) -> (Session, String) {
    let a = &scene.a;
    installed(a);
    share(a, "all");
    a.git(&["config", "register.origin.auto", "true"]);
    let commit = scene.commit(a, "one");
    let session = scene.linked(a, "run_1", &commit);
    assert_eq!(shared_refs(&scene.shared()), Vec::<String>::new());
    (session, commit)
}

// REQ-SYNC-008, REQ-NFR-006: the records of a commit would wait for a command that everybody forgets, or the push would speak
// of things that the user did not ask. (Scenario 14.)
#[test]
fn a_push_is_followed_by_a_sync_in_the_background() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let (session, commit) = automatic(&scene);
        let other = scene.add_remote(a, "other");
        // Neither another command nor a push to another remote publishes.
        for args in [
            &["drain"][..],
            &["show", "HEAD"],
            &["sessions"],
            &["status"],
        ] {
            quiet(a, args).ok();
        }
        assert_eq!(push_to_the_end(a, &["other", "main"]).0, 0);
        assert!(shared_refs(&shared).is_empty());
        assert!(shared_refs(&Store::of_remote(&other)).is_empty());

        // The remote is slow with the branch: a sync that did not wait for the push would not find the commit there.
        let log = a.register_dir().join("log");
        guard(
            &scene.remote,
            "refs/heads/",
            &format!(
                "n=0; while [ ! -s '{}' ] && [ $n -lt 40 ]; do sleep 0.05; n=$((n+1)); done\n",
                text(&log)
            ),
        );
        let (status, printed) = push_to_the_end(a, &["origin", "main"]);
        assert_eq!((status, printed.as_str()), (0, ""));
        wait_until("a line in the log", || !log_lines(a).is_empty());
        let there = shared.refs().contains_key(&session.name_of_ref());
        assert!(there, "the sync did not wait for the push");
        session.is_on(&shared);
        assert_eq!(links(&shared), pairs(&[(&commit, &session)]));
        // One line for the run, without the remote's name (list 49), and it is no failure.
        assert_eq!(log_lines(a).len(), 1);
        let log = std::fs::read_to_string(log).unwrap();
        let place = text(&scene.remote.dir);
        for word in [&session.marks()[..], &["origin", place]].concat() {
            assert!(!log.contains(word), "{word} is in the log");
        }
        let status = document(a, &["status"], 0);
        assert_eq!(status.at("lastFailure"), &Json::Null);
        let remote = standing(a, "origin");
        assert_eq!(remote.at("hasPushWaiting"), &Json::Bool(false));
        assert_eq!(remote.at("notThere").number(), 0);
        assert_eq!(sync_well(a).at("published").text(), "nothing to send");
        shared.assert_sound();
    });
}

// REQ-SYNC-008, REQ-NFR-004: the user would wait at the prompt for a server that is slow with the register. (Scenario 14.)
#[test]
fn a_push_does_not_wait_for_the_sync() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        automatic(&scene);
        // The remote keeps the first push of a register ref until the gate opens.
        let gate = Gate::new(&scene.sandbox, &scene.remote);
        let run = a.git_run(&["push", "-q", "origin", "main"]);
        assert_eq!(run.ok().all(), "");
        assert!(shared_refs(&shared).is_empty(), "the push has waited");
        gate.wait();
        assert!(shared_refs(&shared).is_empty());
        gate.open();
        wait_until("the ledger", || shared.refs().contains_key(LEDGER));
        wait_until("the end of the sync", || !log_lines(a).is_empty());
    });
}

// REQ-SYNC-008, REQ-CAPTURE-008: a register that is broken would stop the user's work. (Scenario 14.)
#[test]
fn a_push_never_fails_because_of_the_register() {
    with_each_git(|git| {
        for broken in ["store.git", "state", "events"] {
            let scene = Scene::new(git);
            let a = &scene.a;
            let (_, commit) = automatic(&scene);
            let path = a.register_dir().join(broken);
            std::fs::remove_dir_all(&path).unwrap();
            std::fs::write(&path, "no directory").unwrap();
            let (status, printed) = push_to_the_end(a, &["origin", "main"]);
            assert_eq!((status, printed.as_str()), (0, ""), "{broken}");
            assert_eq!(scene.remote.git(&["rev-parse", "main"]).trim(), commit);
        }
    });
}

// REQ-SYNC-008, REQ-SYNC-001: a push that did not happen would publish that the commit exists, or a setting alone publish
// without a consent. (Scenario 15.)
#[test]
fn a_push_that_did_not_happen_publishes_nothing() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let (session, commit) = automatic(&scene);
        let before = shared.refs();
        assert_eq!(push_to_the_end(a, &["--dry-run", "origin", "main"]).0, 0);
        assert_eq!(shared.refs(), before, "after a dry run");
        let log = refuse(&scene.remote, "refs/heads/", "no pushes today");
        let (status, printed) = push_to_the_end(a, &["origin", "main"]);
        assert_ne!(status, 0);
        assert!(printed.contains("no pushes today"));
        assert_eq!(lines(&log), 1);
        assert_eq!(shared.refs(), before, "after a rejected push");
        let_in(&scene.remote);

        // Without a consent `register.origin.auto` alone sends nothing.
        quiet(a, &["share", "origin", "none"]).ok();
        a.git(&["config", "register.origin.share", "all"]);
        a.git(&["config", "register.origin.auto", "true"]);
        assert_eq!(push_to_the_end(a, &["origin", "main"]).0, 0);
        assert!(shared_refs(&shared).is_empty(), "sent without a consent");

        share(a, "all");
        a.git(&["config", "register.origin.auto", "true"]);
        scene.commit(a, "two");
        assert_eq!(push_to_the_end(a, &["origin", "main"]).0, 0);
        wait_until("the transcript on the remote", || {
            shared.refs().contains_key(&session.name_of_ref())
        });
        assert_eq!(links(&shared), pairs(&[(&commit, &session)]));
    });
}

// REQ-SYNC-008: the remote may already have a shareable commit. Its presence alone says nothing
// about the outcome of a push of a later, unrelated commit.
#[test]
fn a_push_that_did_not_happen_cannot_publish_earlier_work() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let (session, commit) = automatic(&scene);
        a.git(&["push", "--no-verify", "origin", "main"]);
        let before = shared.refs();
        assert_eq!(before["refs/heads/main"], commit);
        assert!(shared_refs(&shared).is_empty());
        scene.commit(a, "unrelated");

        assert_eq!(push_to_the_end(a, &["--dry-run", "origin", "main"]).0, 0);
        assert_eq!(shared.refs(), before, "after a dry run");
        let log = refuse(&scene.remote, "refs/heads/", "no pushes today");
        let (status, printed) = push_to_the_end(a, &["origin", "main"]);
        assert_ne!(status, 0);
        assert!(printed.contains("no pushes today"));
        assert_eq!(lines(&log), 1);
        assert_eq!(shared.refs(), before, "after a rejected push");
        let_in(&scene.remote);

        assert_eq!(push_to_the_end(a, &["origin", "main"]), silent());
        session.is_on(&shared);
        assert_eq!(links(&shared), pairs(&[(&commit, &session)]));
    });
}

// REQ-SYNC-008, REQ-SYNC-002: the right object on another ref or at a different endpoint
// cannot establish that the update happened. A real push of an annotated tag can.
#[test]
fn a_push_must_update_the_proposed_ref_at_the_pushed_endpoint() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let (session, _) = automatic(&scene);
        a.git(&["push", "--no-verify", "origin", "main"]);
        let before = shared.refs();
        for target in ["main", "main:refs/heads/copy"] {
            assert_eq!(push_to_the_end(a, &["--dry-run", "origin", target]).0, 0);
            assert_eq!(shared.refs(), before, "{target}");
        }
        let other = scene.add_remote(a, "other");
        a.git(&["config", "remote.origin.pushurl", text(&other.dir)]);
        share(a, "all");
        assert_eq!(push_to_the_end(a, &["--dry-run", "origin", "main"]).0, 0);
        assert_eq!(shared.refs(), before);
        assert!(Store::of_remote(&other).refs().is_empty());

        a.git(&["config", "--unset", "remote.origin.pushurl"]);
        share(a, "all");
        a.git(&["tag", "-a", "-m", "new tag", "v1"]);
        assert_eq!(push_to_the_end(a, &["origin", "v1"]), silent());
        session.is_on(&shared);
    });
}

// REQ-SYNC-005, REQ-SYNC-008: a server that refuses would be asked at every push, for ever. (Scenario 15.)
#[test]
fn a_refusal_is_not_tried_again_at_the_next_push() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let (session, _) = automatic(&scene);
        let log = refuse(&scene.remote, "refs/register/", "not these refs");
        let (status, printed) = push_to_the_end(a, &["origin", "main"]);
        assert_eq!((status, printed.as_str()), (0, ""));
        wait_until("the refusal", || state(a, "origin", "error").is_some());
        assert!(lines(&log) > 0);
        let remote = standing(a, "origin");
        assert_eq!(remote.at("error.kind").text(), "refused");
        // No sync has finished since the push.
        assert_eq!(remote.at("hasPushWaiting"), &Json::Bool(true));
        quiet(a, &["status"]).ok().says("origin").says("refused");
        take_log(&log);

        for (name, accepts) in [("two", false), ("three", true)] {
            if accepts {
                let_in(&scene.remote);
            }
            scene.commit(a, name);
            let (status, printed) = push_to_the_end(a, &["origin", "main"]);
            assert_eq!((status, printed.as_str()), (0, ""));
            assert_eq!(lines(&log), 0, "tried again");
            assert!(shared_refs(&shared).is_empty(), "tried again");
        }
        assert_eq!(sync(a, 0).at("published").text(), "done");
        session.is_on(&shared);
        assert!(standing(a, "origin").get("error").is_none());

        // And from here on it works by itself again.
        let commit = scene.commit(a, "four");
        let next = scene.linked(a, "run_2", &commit);
        assert_eq!(push_to_the_end(a, &["origin", "main"]).0, 0);
        wait_until("the next transcript", || {
            shared.refs().contains_key(&next.name_of_ref())
        });
    });
}

// REQ-SYNC-008, REQ-QUERY-009: a push would start something that nobody asked for, or nobody learn that records wait.
// (Scenario 15.)
#[test]
fn a_push_starts_nothing_unless_it_is_asked_to() {
    with_each_git(|git| {
        for setting in [None, Some("false")] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            let (session, _) = automatic(&scene);
            match setting {
                Some(value) => a.git(&["config", "register.origin.auto", value]),
                None => a.git(&["config", "--unset", "register.origin.auto"]),
            };
            let waits = |repo: &Repo| standing(repo, "origin").at("hasPushWaiting").clone();
            assert_eq!(waits(a), Json::Bool(false));
            let (status, printed) = push_to_the_end(a, &["origin", "main"]);
            assert_eq!((status, printed.as_str()), (0, ""));
            assert!(shared_refs(&shared).is_empty(), "{setting:?}");
            assert!(log_lines(a).is_empty(), "{setting:?}");
            assert_eq!(waits(a), Json::Bool(true));
            quiet(a, &["drain"]).ok();
            assert_eq!(waits(a), Json::Bool(true), "the drain took it");
            sync_well(a);
            assert_eq!(waits(a), Json::Bool(false));
            session.is_on(&shared);
        }
    });
}

// REQ-SYNC-008, REQ-SYNC-005: a process that nobody sees would wait for a password for ever, and nobody learn why nothing
// arrives. (Scenario 16.)
#[test]
fn a_background_sync_never_asks_for_a_password() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let (session, commit) = automatic(&scene);
        login_transport(&scene.sandbox);
        let url = format!("login::{}", text(&scene.remote.dir));
        a.git(&["remote", "set-url", "origin", &url]);
        share(a, "all");
        let asked = login_once(&scene, a);
        // The person types the password for the push. The sync afterwards has nobody to ask.
        let (status, printed) = push_to_the_end(a, &["origin", "main"]);
        assert_eq!((status, printed.as_str()), (0, ""));
        assert_eq!(scene.remote.git(&["rev-parse", "main"]).trim(), commit);
        wait_until("the end of the sync", || !log_lines(a).is_empty());
        let asked = take_log(&asked);
        let mut calls = asked.lines();
        assert_eq!(calls.next(), Some("prompt= manager="), "the user's push");
        let mut calls = calls.peekable();
        assert!(calls.peek().is_some(), "the sync did not get that far");
        let mut quiet_calls = calls.clone();
        assert!(
            quiet_calls.all(|call| call == "prompt=0 manager=never"),
            "{asked}"
        );
        assert!(shared_refs(&shared).is_empty());

        // Said as the last failure, with a push that waits, and nothing that keeps the next push from trying (list 52).
        let status = document(a, &["status"], 0);
        assert_ne!(status.at("lastFailure"), &Json::Null, "{status:?}");
        let remote = standing(a, "origin");
        assert_eq!(remote.at("hasPushWaiting"), &Json::Bool(true));
        assert!(remote.get("error").is_none(), "{remote:?}");
        assert!(state(a, "origin", "error").is_none());
        let run = quiet(a, &["status"]);
        run.ok().says("origin").hides(e2e::scene::LOGIN.1);

        credential_helper(&scene.sandbox, a);
        scene.commit(a, "two");
        assert_eq!(push_to_the_end(a, &["origin", "main"]), silent());
        wait_until("the transcript on the remote", || {
            shared.refs().contains_key(&session.name_of_ref())
        });
        session.is_on(&shared);
        let waits = standing(a, "origin").at("hasPushWaiting").clone();
        assert_eq!(waits, Json::Bool(false));
    });
}

// REQ-SYNC-008, REQ-SYNC-009: a window that asks for a password would come up some time after a push, from a program that the
// user did not start. (List 53.)
#[test]
fn a_background_sync_opens_no_window_for_a_password() {
    with_each_git(|git| {
        for how in ["GIT_ASKPASS", "SSH_ASKPASS", "core.askPass"] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            let (session, _) = automatic(&scene);
            login_transport(&scene.sandbox);
            let url = format!("login::{}", text(&scene.remote.dir));
            a.git(&["remote", "set-url", "origin", &url]);
            share(a, "all");
            let (window, started) = password_window(&scene);
            let variables: &[(&str, &str)] = if how == "core.askPass" {
                a.git(&["config", how, text(&window)]);
                &[]
            } else {
                &[(how, text(&window))]
            };
            // The helper has the password for the push itself, so nobody has to be asked for that.
            let asked = login_once(&scene, a);
            let push = push_to_the_end_with(a, &["origin", "main"], variables);
            assert_eq!(push, silent());
            wait_until("the end of the sync", || !log_lines(a).is_empty());
            assert!(lines(&asked) > 1, "the sync did not get that far");
            assert_eq!(lines(&started), 0, "{how}: a window came up");
            assert!(shared_refs(&shared).is_empty());

            // Somebody who types `sync` is there to answer.
            let sync = ["sync", "origin"];
            let run = scene.sandbox.env.register_with(&a.dir, &sync, variables);
            run.ok();
            assert!(lines(&started) > 0, "{how}: nobody was asked");
            session.is_on(&shared);
        }
    });
}

// REQ-SYNC-008, REQ-SYNC-009: ssh would ask for a passphrase in the background; or the command that the user configured, which
// alone reaches the server, would be replaced. (Scenario 16.)
#[test]
fn a_background_sync_tells_ssh_not_to_ask() {
    with_each_git(|git| {
        for own_command in [false, true] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            let (session, _) = automatic(&scene);
            let mut log = ssh_stand_in(&scene.sandbox);
            a.git(&["remote", "set-url", "origin", &ssh_url(&scene.remote)]);
            share(a, "all");
            if own_command {
                let program = scene.sandbox.path("home/my-connection");
                let mine = scene.sandbox.path("mine.log");
                ssh_program(&scene.sandbox, &program, &mine);
                a.git(&["config", "core.sshCommand", text(&program)]);
                assert_eq!(lines(&log), 0);
                log = mine;
            }
            assert_eq!(push_to_the_end(a, &["origin", "main"]).0, 0);
            wait_until("the transcript on the remote", || {
                shared.refs().contains_key(&session.name_of_ref())
            });
            wait_until("the end of the sync", || !log_lines(a).is_empty());
            let calls = take_log(&log);
            let quiet = calls.lines().filter(|call| call.contains("BatchMode=yes"));
            let quiet = quiet.count();
            if own_command {
                assert_eq!(quiet, 0, "{calls}");
                assert!(calls.lines().count() > 1, "{calls}");
                assert_eq!(lines(&scene.sandbox.path("ssh.log")), 0);
            } else {
                // All but the user's own push.
                let users: Vec<&str> = calls
                    .lines()
                    .filter(|call| !call.contains("BatchMode=yes"))
                    .collect();
                assert_eq!(users.len(), 1, "{calls}");
                assert!(users[0].contains("receive-pack"), "{calls}");
                assert!(quiet > 0);
            }
        }
    });
}

// ------------------------------------------------------------------------------------------------------------ status

// REQ-QUERY-009, REQ-SYNC-001, REQ-PRIV-001: the user would have to run a `sync` to learn whether there is anything to do, or
// `status` would ask the network. (Scenario 17.)
#[test]
fn status_says_how_things_stand_with_each_remote() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let log = ssh_stand_in(&scene.sandbox);
        scene.set_url(&ssh_url(&scene.remote));
        let fresh = document(b, &["status"], 0);
        assert!(fresh.at("remotes").items().is_empty(), "{fresh:?}");

        // Level, consent, records that are not there, unfinished deletions; and the same in the text.
        let mut texts: Vec<String> = Vec::new();
        let mut look = |repo: &Repo, expected: (&str, &str, u64, u64)| -> Json {
            take_log(&log);
            let remote = standing(repo, "origin");
            let found = (
                remote.at("level").text(),
                remote.at("consent").text(),
                remote.at("notThere").number(),
                remote.at("purging").number(),
            );
            assert_eq!(found, expected, "{remote:?}");
            let run = quiet(repo, &["status"]);
            run.ok().says("origin").is_safe_for_a_terminal();
            assert_eq!(lines(&log), 0, "`status` used the network");
            let about = run.out();
            let about: Vec<&str> = about.lines().filter(|l| l.contains("origin")).collect();
            texts.push(about.join("\n"));
            remote
        };

        // Never shared, and read from.
        scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        let remote = look(a, ("ledger", "stands", 2, 0));
        assert!(remote.get("fetchedAt").is_none(), "{remote:?}");
        sync_well(a);
        let remote = look(a, ("ledger", "stands", 0, 0));
        assert!(remote.at("fetchedAt").text().ends_with('Z'));
        for key in ["error", "changed"] {
            assert!(remote.get(key).is_none(), "{remote:?}");
        }
        quiet(b, &["fetch", "origin"]).ok();
        look(b, ("none", "none", 0, 0));
        scene.linked(b, "run_2", &b.head());
        look(b, ("none", "none", 2, 0));

        // Shared, with a record that waits, also for the push of its commit.
        let session = scene.linked(a, "run_3", &scene.commit(a, "unpushed"));
        look(a, ("ledger", "stands", 2, 0));
        a.git(&["push", "-q", "origin", "main"]);
        sync_well(a);

        // Refused.
        let before = look(a, ("ledger", "stands", 0, 0));
        scene.linked(a, "run_4", &a.head());
        refuse(&scene.remote, "refs/register/", "not now");
        sync(a, 2);
        let remote = look(a, ("ledger", "stands", 2, 0));
        assert_eq!(remote.at("error.kind").text(), "refused");
        assert!(remote.at("error.at").text().ends_with('Z'));
        assert!(remote.at("fetchedAt").text() >= before.at("fetchedAt").text());

        // A deletion that is not finished. Its tombstone is one more record that is not there.
        quiet(a, &["purge", &session.key]).status(2);
        assert!(unfinished(a, &session).is_some());
        look(a, ("ledger", "stands", 3, 1));
        let_in(&scene.remote);
        sync_well(a);
        look(a, ("ledger", "stands", 0, 0));

        // Another place under the same name.
        a.git(&["remote", "set-url", "origin", text(&scene.remote.dir)]);
        let remote = look(a, ("ledger", "share again", 0, 0));
        assert_eq!(remote.at("changed").strings(), ["urls"]);

        // Each state that differs reads differently: waiting, all there, never shared, refused, a deletion, share again.
        let differ = [0, 1, 2, 6, 7, 9];
        for (n, one) in differ.iter().enumerate() {
            for other in &differ[n + 1..] {
                assert_ne!(texts[*one], texts[*other], "{one} and {other}");
            }
        }
    });
}
