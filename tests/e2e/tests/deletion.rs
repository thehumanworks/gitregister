//! ARCHITECTURE §9.1, "Deletion": what `purge` and `scrub` remove, here, on the remotes and in the other clones. Written from
//! the specification before the commands existed (packet M4-6b).
//!
//! A remote keeps an object that no ref reaches until it prunes; the tests prune it (`e2e::removal::prune`) before they
//! look for words there. "List <n>" names an entry of `docs/plan/reports/M4-6b-e2e-deletion.md`.
//!
//! Every test runs a second time with the Git named by `GITREGISTER_TEST_OLD_GIT`.

use std::collections::BTreeSet;

use e2e::removal::{
    Signer, assert_nowhere, bring, call_secret, prune, push_to_the_end, refs_of, signing_program,
    standing, tombstones, unfinished, with_codeword,
};
use e2e::scene::{
    Gate, Scene, Session, about, assert_said, document, let_in, lines, links, pairs, quiet, refuse,
    refused, register_files, share, shared_refs, ssh_stand_in, ssh_url, start_sync, state, sync,
    sync_well, why,
};
use e2e::transport::{LEDGER, take_log, with_each_git};
use e2e::{Format, Json, Repo, Store, text};

/// The paths of the records of a store or a remote.
fn paths(store: &Store) -> BTreeSet<String> {
    store.ledger().into_keys().collect()
}

/// Checks that a document holds none of `words`: a message is no place for them either (REQ-NFR-006).
#[track_caller]
fn assert_silent(document: &Json, words: &[&str]) {
    for said in document.strings() {
        for word in words {
            assert!(!said.contains(word), "{word} is in the document");
        }
    }
}

/// The subjects of the commits of a store's ledger, newest first.
fn subjects(store: &Store) -> Vec<String> {
    let log = store.git(&["log", "--first-parent", "--format=%s", LEDGER]);
    log.lines().map(str::to_string).collect()
}

/// A session that is linked to the head of `origin`, shared with its transcript, and known to the other clone's ledger.
#[track_caller]
fn shared_session(scene: &Scene, name: &str) -> Session {
    let session = scene.linked(&scene.a, name, &scene.a.head());
    share(&scene.a, "all");
    sync_well(&scene.a);
    quiet(&scene.b, &["fetch", "origin"]).ok();
    session
}

/// D103, MODEL-auto-sync "A purge that signs". A standalone deletion sends no other
/// records and takes no last look at pushes. Its success ends the deletion, while
/// a push that stepped back still has the original reason for waiting.
#[track_caller]
fn still_blocked(repo: &Repo, error: &Json) -> Json {
    assert_eq!(state(repo, "origin", "error").as_ref(), Some(error));
    let remote = standing(repo, "origin");
    assert_eq!(remote.at("purging").number(), 0);
    assert_eq!(remote.at("error.kind"), error.at("kind"));
    remote
}

// --------------------------------------------------------------------------------------------------------------- purge

// REQ-PRIV-002, REQ-NFR-006: after a leak the user would read "deleted" while the text is still in a pack, on the remote
// or in a colleague's clone. (Scenario 1.)
#[test]
fn a_purged_session_is_gone_everywhere() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
        let stays = scene.linked(a, "run_2", &a.head());
        let gone = shared_session(&scene, "run_1");
        for session in [&gone, &stays] {
            bring(b, &scene.remote, session, true);
        }
        let had = a.store().snapshot(&gone.key);
        let before = paths(&shared);

        let done = document(a, &["purge", &gone.key], 0);
        assert_silent(&done, &gone.marks());
        let named = Json::parse(&gone.named()).unwrap();
        assert_eq!(done.at("session").canonical(), named.canonical());
        assert_eq!(done.at("isDryRun"), &Json::Bool(false));
        assert_eq!(done.at("wasKnown"), &Json::Bool(true));
        assert_eq!(done.at("here.snapshots").number(), 1);
        // The transcript without its manifest.
        assert_eq!(done.at("here.bytes").number(), had.transcript.len() as u64);
        assert_eq!(done.at("remotes").items().len(), 1);
        let origin = about(&done, "origin");
        assert_eq!(origin.at("result").text(), "done", "{origin:?}");
        assert!(origin.get("error").is_none());
        // The agent's own file is not touched, and the command says that it is there.
        let file = gone.file(&scene.sandbox);
        assert_eq!(done.at("sourceFile").text(), text(&file));
        assert!(file.exists());

        prune(&scene.remote);
        for store in [&a.store(), &shared] {
            assert!(refs_of(store, &gone).is_empty());
            assert_eq!(tombstones(store, &gone), ["whole session"]);
        }
        assert_nowhere(&gone.marks(), &[&a.store(), &shared]);
        assert!(subjects(&a.store()).contains(&"purge".to_string()));
        assert!(unfinished(a, &gone).is_none());
        // The one commit on the remote adds the tombstone and nothing else.
        assert_eq!(subjects(&shared)[0], "publish");
        let new: Vec<String> = paths(&shared).difference(&before).cloned().collect();
        assert_eq!(new.len(), 1, "{new:?}");
        assert!(new[0].starts_with("tombstones/"));
        assert_eq!(paths(&shared).len(), before.len() + 1);

        let shown = document(a, &["show", "HEAD"], 0);
        assert_silent(&shown, &gone.marks());
        let run = quiet(a, &["show", "HEAD"]);
        run.ok().says(&gone.key).says("purged").hides(&gone.title);
        let state = document(a, &["transcript", &gone.key], 2);
        assert_eq!(state.at("transcript.state").text(), "purged");

        let result = sync_well(b);
        assert_eq!(result.at("arrived.tombstones").number(), 1);
        assert_eq!(result.at("arrived.removedHere").number(), 1);
        assert!(refs_of(&b.store(), &gone).is_empty());
        assert_nowhere(&gone.marks(), &[&b.store()]);
        quiet(b, &["show", "HEAD"]).ok().says("purged");
        for store in [&a.store(), &b.store(), &shared] {
            stays.is_on(store);
            store.assert_sound();
        }
    });
}

// REQ-PRIV-002, REQ-STORE-007: the fetch itself sweeps a killed writer's temporary ref before it sees the tombstone.
#[test]
fn a_purge_reaches_a_killed_writers_draft() {
    with_each_git(|git| purge_draft(&Scene::new(git), false));
}

// REQ-PRIV-002, REQ-STORE-007: an unrelated write already swept the ref, leaving the transcript unreachable in a pack.
#[test]
fn a_purge_reaches_a_killed_writers_draft_after_an_import() {
    with_each_git(|git| purge_draft(&Scene::new(git), true));
}

fn purge_draft(scene: &Scene, import_first: bool) {
    let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
    let stays = scene.linked(b, "run_2", &b.head());
    let gone = scene.linked(a, "run_1", &a.head());
    share(a, "ledger");
    sync_well(a);
    gone.is_not_on(&shared);

    // Copy just the session tree and its commit into B, as after fast-import and before either
    // ref transaction (§5.1). B never imported this session or fetched a ledger that named it.
    let store = b.store();
    let id = e2e::session_id(&gone.key);
    let draft = format!("refs/register/tmp/1766430000000000000-2-3/{id}");
    let limit = if import_first { 1 } else { 100 };
    store.git(&[
        "-c",
        &format!("fetch.unpackLimit={limit}"),
        "fetch",
        "--no-write-fetch-head",
        "--no-tags",
        &e2e::transport::url(&a.store().path),
        &format!("{}:{draft}", gone.name_of_ref()),
    ]);
    assert_eq!(refs_of(&store, &gone), [draft.as_str()]);
    let (blob, _) = store
        .objects()
        .into_iter()
        .find(|(_, bytes)| String::from_utf8_lossy(bytes).contains(&gone.answer))
        .expect("the draft's transcript is in B");
    let loose = store.path.join("objects").join(&blob[..2]).join(&blob[2..]);
    assert_eq!(loose.is_file(), !import_first);
    let other = Session::new(&b.dir, "run_3");
    if import_first {
        other.import(&scene.sandbox, b);
        assert!(refs_of(&store, &gone).is_empty());
    }
    assert!(store.entries(&gone.key).is_empty());
    assert!(tombstones(&store, &gone).is_empty());
    assert_eq!(links(&store), pairs(&[(&b.head(), &stays)]));
    quiet(a, &["purge", &gone.key]).ok();
    assert_eq!(tombstones(&shared, &gone), ["whole session"]);
    assert_nowhere(&gone.marks(), &[&a.store(), &shared]);

    for _ in 0..2 {
        quiet(b, &["fetch", "origin"]).ok();
        assert_eq!(tombstones(&store, &gone), ["whole session"]);
        assert!(refs_of(&store, &gone).is_empty());
        // Inspect every object before even a reader has a chance to do more cleanup.
        let remaining = gone.marks().map(|word| store.find(word));
        let state = document(b, &["transcript", &gone.key], 2);
        assert_eq!(state.at("transcript.state").text(), "purged");
        assert!(
            remaining.iter().all(Vec::is_empty),
            "fetch left purged content in {remaining:?}"
        );
        stays.is_on(&store);
        assert!(links(&store).contains(&(b.head(), stays.key.clone())));
        if import_first {
            other.is_on(&store);
        }
        store.assert_sound();
    }
}

// REQ-PRIV-002: the agent's file is still on the disk, and the next capture would bring everything back. (Scenario 2.)
#[test]
fn a_purged_session_cannot_come_back() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
        let (session, mut agent) = Session::for_queue(&scene.sandbox, a);
        session.link(a, "HEAD");
        share(a, "all");
        // Prove the same event captures this file before the tombstone exists.
        let first = session.leave_event(&agent, a);
        sync_well(a);
        assert!(!first.exists());
        session.is_on(&shared);
        quiet(b, &["fetch", "origin"]).ok();
        // An event of it waits while the command runs.
        let late = session.grown("saidlater");
        agent.response("saidlater");
        let event = late.leave_event(&agent, a);
        quiet(a, &["purge", &session.key]).ok();
        assert!(!event.exists(), "the event still waits");
        sync_well(b);

        let words = [&session.marks()[..], &["saidlater"]].concat();
        for repo in [a, b] {
            let ledger = repo.store().ledger_head();
            for (again, name) in [(&session, "as it was"), (&late, "grown")] {
                again.import(&scene.sandbox, repo);
                let file = text(&session.file(&scene.sandbox)).to_string();
                let result = document(repo, &["import", &file], 0);
                assert_eq!(result.at("result").text(), "purged", "{name}");
            }
            let event = late.leave_event(&agent, repo);
            e2e::eventually(
                "the event of the purged session was consumed",
                || {
                    quiet(repo, &["drain"]).ok();
                    (!event.exists()).then_some(())
                },
                || repo.state_of_the_register(),
            );
            assert!(!event.exists(), "the event still waits");
            assert!(refs_of(&repo.store(), &session).is_empty());
            assert_nowhere(&words, &[&repo.store()]);
            assert_eq!(repo.store().ledger_head(), ledger);

            share(repo, "all");
            sync_well(repo);
        }
        prune(&scene.remote);
        assert!(refs_of(&shared, &session).is_empty());
        assert_nowhere(&words, &[&shared]);
        assert_eq!(tombstones(&shared, &session), ["whole session"]);
    });
}

// REQ-PRIV-002, REQ-SYNC-005: a server that says no, or is away for an hour, would keep the content and nobody would come
// back to it. (Scenario 3.)
#[test]
fn a_deletion_that_a_remote_does_not_take_is_finished_later() {
    with_each_git(|git| {
        for (how, by) in [
            ("refused", "purge"),
            ("refused", "sync"),
            ("unreachable", "purge"),
            ("unreachable", "sync"),
            ("unfit", "purge"),
            ("unfit", "sync"),
        ] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            let session = shared_session(&scene, "run_1");
            if how == "unreachable" {
                // A remote that is no longer shared is finished as well.
                quiet(a, &["share", "origin", "none"]).ok();
            }
            let before = shared.refs();
            let elsewhere = scene.sandbox.path("elsewhere");
            match how {
                "refused" => {
                    refuse(&scene.remote, "refs/register/", "no deletions here");
                }
                "unfit" => {
                    a.git(&["config", "remote.origin.mirror", "true"]);
                }
                _ => std::fs::rename(&scene.remote.dir, &elsewhere).unwrap(),
            }

            let all = document(a, &["purge", &session.key], 2);
            assert_eq!(about(&all, "origin").at("result").text(), how);
            why(&all, "origin");
            // Here it is gone in any case.
            assert_nowhere(&session.marks(), &[&a.store()]);
            let file = unfinished(a, &session).expect("a note of what is not finished");
            assert_eq!(file.at("kind").text(), "purge");
            assert_eq!(file.at("remotes").items().len(), 1);
            let note = file.at("remotes.0");
            assert_eq!(note.at("remote").text(), "origin");
            assert_eq!(note.at("last").text(), how);
            assert_eq!(note.at("ref").text(), before[&session.name_of_ref()]);
            assert_eq!(standing(a, "origin").at("purging").number(), 1);
            let kind = state(a, "origin", "error").map(|error| error.at("kind").text().to_string());
            assert_eq!(kind, (how == "refused").then(|| "refused".to_string()));

            // Still not possible: a `sync` tries it, and is not done with the remote.
            let all = document(a, &["sync", "origin"], 2);
            why(&all, "origin");
            assert!(unfinished(a, &session).is_some());
            let refusal = (how == "refused").then(|| {
                let error = state(a, "origin", "error").expect("the sync was refused too");
                assert_eq!(error.at("kind").text(), "refused");
                error
            });

            match how {
                "refused" => let_in(&scene.remote),
                "unfit" => {
                    a.git(&["config", "--unset", "remote.origin.mirror"]);
                }
                _ => std::fs::rename(&elsewhere, &scene.remote.dir).unwrap(),
            }
            quiet(a, &["fetch", "origin"]).ok();
            assert_eq!(shared.refs(), before, "`fetch` sent something");
            assert!(unfinished(a, &session).is_some());

            if by == "purge" {
                let done = document(a, &["purge", &session.key], 0);
                assert_eq!(about(&done, "origin").at("result").text(), "done");
            } else {
                sync_well(a);
            }
            assert!(unfinished(a, &session).is_none(), "{how}, by {by}");
            assert_eq!(standing(a, "origin").at("purging").number(), 0);
            assert!(refs_of(&shared, &session).is_empty());
            assert_eq!(tombstones(&shared, &session), ["whole session"]);
            prune(&scene.remote);
            assert_nowhere(&session.marks(), &[&shared]);
            if by == "purge"
                && let Some(error) = refusal
            {
                still_blocked(a, &error);
                sync_well(a);
            }
            assert!(state(a, "origin", "error").is_none(), "{how}, by {by}");
        }
    });
}

// REQ-PRIV-002: the transcript would go before the record that says so, and the next clone put it back.
#[test]
fn the_tombstone_is_on_a_remote_before_the_transcript_goes() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let session = shared_session(&scene, "run_1");
        refuse(&scene.remote, "refs/register/ledger", "no records");
        let before = shared.refs();
        let all = document(a, &["purge", &session.key], 2);
        assert_eq!(about(&all, "origin").at("result").text(), "refused");
        assert_eq!(shared.refs(), before);
        let_in(&scene.remote);
        quiet(a, &["purge", &session.key]).ok();
        assert!(refs_of(&shared, &session).is_empty());
    });
}

// REQ-PRIV-002, REQ-SYNC-005: a clone that is in the middle of a `sync` would put back what is purged at that moment.
#[test]
fn a_purge_during_the_sync_of_another_clone_holds() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
        let session = shared_session(&scene, "run_1");
        bring(b, &scene.remote, &session, true);
        session.grown("saidmeanwhile").import(&scene.sandbox, b);
        let other = scene.linked(b, "run_2", &b.head());
        share(b, "all");

        let gate = Gate::new(&scene.sandbox, &scene.remote);
        let running = start_sync(b);
        gate.wait();
        let done = document(a, &["purge", &session.key], 0);
        assert_eq!(about(&done, "origin").at("result").text(), "done");
        gate.open();
        let run = running.wait();
        let result = about(&run.ok().json(), "origin");
        assert_eq!(result.at("published").text(), "done", "{result:?}");
        assert!(result.at("tries").number() > 1, "{result:?}");

        prune(&scene.remote);
        for store in [&shared, &b.store()] {
            assert!(refs_of(store, &session).is_empty());
            assert_nowhere(&session.marks(), &[store]);
            assert_nowhere(&["saidmeanwhile"], &[store]);
            assert_eq!(tombstones(store, &session), ["whole session"]);
            other.is_on(store);
            store.assert_sound();
        }
    });
}

// REQ-LEDGER-004, REQ-PRIV-002: a deletion is a published commit too, and `verify` would call it a forgery.
#[test]
fn the_commit_of_a_deletion_is_signed_when_it_must_be() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let signer = Signer::new(&scene, "ada");
        signer.set(a);
        let (scrubbed, word) = with_codeword(&scene, a, "run_2");
        scrubbed.link(a, "HEAD");
        let session = shared_session(&scene, "run_1");
        assert!(!signer.signed(&scene.remote, &shared.refs()[LEDGER]));
        a.git(&["config", "register.sign", "true"]);
        call_secret(a, &word);
        for args in [["purge", &session.key], ["scrub", &scrubbed.key]] {
            let before = shared.refs()[LEDGER].clone();
            quiet(a, &args).ok();
            let after = shared.refs()[LEDGER].clone();
            assert_ne!(after, before, "{args:?}");
            assert!(signer.signed(&scene.remote, &after), "{args:?}");
        }
    });
}

// REQ-PRIV-002, REQ-PRIV-003, REQ-LEDGER-004: a leak would stay published until somebody finds a key, or a tombstone without a
// signature make the ledger fail `verify` for everybody. (List 44.)
#[test]
fn a_deletion_does_not_wait_for_a_signature() {
    with_each_git(|git| {
        for (command, by) in [
            ("purge", "purge"),
            ("purge", "sync"),
            ("scrub", "scrub"),
            ("scrub", "sync"),
        ] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            a.register(&["init", "--no-agents"]).ok();
            let (session, word) = with_codeword(&scene, a, "run_1");
            session.link(a, "HEAD");
            share(a, "all");
            sync_well(a);
            let old = a.store().snapshot(&session.key).id;
            let signer = Signer::new(&scene, "ada");
            signer.set(a);
            a.git(&["config", "register.sign", "true"]);
            let log = signing_program(&scene, a, false);
            call_secret(a, &word);
            let ledger = shared.refs()[LEDGER].clone();

            let all = document(a, &[command, &session.key], 2);
            let origin = about(&all, "origin");
            assert_eq!(origin.at("result").text(), "not signed", "{origin:?}");
            why(&all, "origin");
            assert!(lines(&log) > 0);
            // The content is gone, there and here, and no commit without a signature was sent.
            prune(&scene.remote);
            session.is_not_on(&shared);
            assert_nowhere(&[&word], &[&shared, &a.store()]);
            assert_eq!(shared.refs()[LEDGER], ledger);
            if command == "scrub" {
                assert_eq!(origin.at("sent"), &Json::Bool(false));
                session.is_on(&a.store());
            }
            let note = unfinished(a, &session).expect("a note of what is not finished");
            assert_eq!(note.at("kind").text(), command);
            assert_eq!(note.at("remotes.0.remote").text(), "origin");
            assert_eq!(note.at("remotes.0.last").text(), "not signed");
            let remote = standing(a, "origin");
            assert_eq!(remote.at("purging").number(), 1);
            assert_eq!(remote.at("error.kind").text(), "unsigned");
            let error = state(a, "origin", "error").expect("the key refused");
            assert_eq!(error.at("kind").text(), "unsigned");

            // The automatic sync does not start the program again.
            take_log(&log);
            a.git(&["config", "register.origin.auto", "true"]);
            scene.commit(a, "more");
            assert_eq!(push_to_the_end(a, &["origin", "main"]).0, 0);
            assert_eq!(lines(&log), 0, "signed in the background again");
            assert_eq!(shared.refs()[LEDGER], ledger);

            // With a key the tombstone follows, and what may take the place of the old transcript.
            signing_program(&scene, a, true);
            if by == "sync" {
                sync_well(a);
            } else {
                let done = document(a, &[command, &session.key], 0);
                assert_eq!(about(&done, "origin").at("result").text(), "done");
            }
            assert!(unfinished(a, &session).is_none(), "{command}, by {by}");
            assert!(signer.signed(&scene.remote, &shared.refs()[LEDGER]));
            if command == "purge" {
                assert_eq!(tombstones(&shared, &session), ["whole session"]);
                assert!(refs_of(&shared, &session).is_empty());
            } else {
                assert_eq!(tombstones(&shared, &session), [old.as_str()]);
                session.is_on(&shared);
            }
            assert_nowhere(&[&word], &[&shared]);
            shared.assert_sound();
            if by != "sync" {
                let remote = still_blocked(a, &error);
                assert_eq!(remote.at("hasPushWaiting"), &Json::Bool(true));
                sync_well(a);
            }
            assert!(state(a, "origin", "error").is_none(), "{command}, by {by}");
        }
    });
}

// REQ-SYNC-005, REQ-SYNC-008, REQ-PRIV-002: a server that refuses a deletion would be asked at every push, or the person who
// asks again be put off. (List 57.)
#[test]
fn a_refused_deletion_is_not_tried_again_at_every_push() {
    with_each_git(|git| {
        for command in ["purge", "scrub"] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            a.register(&["init", "--no-agents"]).ok();
            let (session, word) = with_codeword(&scene, a, "run_1");
            session.link(a, "HEAD");
            share(a, "all");
            sync_well(a);
            let old = a.store().snapshot(&session.key).id;
            a.git(&["config", "register.origin.auto", "true"]);
            call_secret(a, &word);
            let log = refuse(&scene.remote, "refs/register/", "no deletions here");
            for by in [&[command, session.key.as_str()][..], &["sync", "origin"]] {
                // By hand it is tried each time, and remembered each time.
                why(&document(a, by, 2), "origin");
                assert!(lines(&log) > 0, "{by:?} did not try");
                take_log(&log);
                let error = state(a, "origin", "error").expect("the refusal is remembered");
                assert_eq!(error.at("kind").text(), "refused");
                scene.commit(a, by[0]);
                assert_eq!(push_to_the_end(a, &["origin", "main"]).0, 0);
                assert_eq!(lines(&log), 0, "tried again at a push");
            }
            let error = state(a, "origin", "error").expect("the last refusal still stands");
            assert_eq!(error.at("kind").text(), "refused");
            let_in(&scene.remote);
            scene.commit(a, "accepted");
            assert_eq!(push_to_the_end(a, &["origin", "main"]).0, 0);
            assert!(tombstones(&shared, &session).is_empty());
            quiet(a, &[command, &session.key]).ok();
            assert_eq!(tombstones(&shared, &session).len(), 1);
            let expected = if command == "purge" {
                "whole session"
            } else {
                old.as_str()
            };
            assert_eq!(tombstones(&shared, &session), [expected]);
            assert!(unfinished(a, &session).is_none());
            let remote = still_blocked(a, &error);
            assert_eq!(remote.at("hasPushWaiting"), &Json::Bool(true));
            sync_well(a);
            assert!(state(a, "origin", "error").is_none());
        }
    });
}

// REQ-PRIV-002: the tombstone was taken and the transcript stays, and the user would hear that all is done.
#[test]
fn a_remote_that_takes_the_tombstone_and_keeps_the_transcript_is_not_done() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let session = shared_session(&scene, "run_1");
        refuse(&scene.remote, "refs/register/sessions/", "it stays");
        let run = quiet(a, &["purge", &session.key]);
        run.status(2);
        assert_said(&run, &["origin"], &["origin"]);
        assert_eq!(tombstones(&shared, &session), ["whole session"]);
        session.is_on(&shared);
        assert!(unfinished(a, &session).is_some());
        let_in(&scene.remote);
        sync_well(a);
        assert!(refs_of(&shared, &session).is_empty());
        assert!(unfinished(a, &session).is_none());
    });
}

// REQ-PRIV-002: the first remote that fails would end the command, or a remote that never had anything be asked.
#[test]
fn a_remote_that_fails_does_not_stop_the_deletion_at_the_others() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let away = scene.add_remote(a, "away");
        let never = scene.add_remote(a, "never");
        a.git(&["push", "-q", "away", "main"]);
        quiet(a, &["share", "away", "all"]).ok();
        let session = shared_session(&scene, "run_1");
        quiet(a, &["sync"]).ok();
        session.is_on(&Store::of_remote(&away));
        std::fs::rename(&away.dir, scene.sandbox.path("elsewhere")).unwrap();

        let all = document(a, &["purge", &session.key], 2);
        let results: Vec<(&str, &str)> = all
            .at("remotes")
            .items()
            .iter()
            .map(|remote| (remote.at("remote").text(), remote.at("result").text()))
            .collect();
        assert_eq!(results, [("away", "unreachable"), ("origin", "done")]);
        assert!(refs_of(&shared, &session).is_empty());
        assert!(Store::of_remote(&never).refs().is_empty());
        let file = unfinished(a, &session).expect("a note of what is not finished");
        assert_eq!(file.at("remotes").items().len(), 1, "{file:?}");
        assert_eq!(file.at("remotes.0.remote").text(), "away");
    });
}

// REQ-PRIV-002, REQ-SYNC-001: a remote that the user no longer shares with would keep the data, and the tool that could
// remove it refuse. (Scenario 4.)
#[test]
fn a_deletion_needs_no_consent() {
    with_each_git(|git| {
        for remains in ["level none", "another URL", "ledger only"] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            let session = if remains == "ledger only" {
                let session = scene.linked(a, "run_1", &a.head());
                share(a, "ledger");
                sync_well(a);
                session
            } else {
                shared_session(&scene, "run_1")
            };
            match remains {
                "level none" => drop(quiet(a, &["share", "origin", "none"])),
                "another URL" => {
                    let path = text(&scene.remote.dir);
                    drop(a.git(&["remote", "set-url", "origin", path]));
                }
                _ => {}
            }
            let other = scene.linked(a, "run_2", &a.head());
            let done = document(a, &["purge", &session.key], 0);
            assert_eq!(about(&done, "origin").at("result").text(), "done");
            assert!(refs_of(&shared, &session).is_empty(), "{remains}");
            assert_eq!(tombstones(&shared, &session), ["whole session"]);
            // It is a deletion and no `sync`: what waits stays.
            assert_eq!(links(&shared), pairs(&[(&a.head(), &session)]));
            other.is_not_on(&shared);
            shared.assert_sound();
        }
    });
}

// REQ-PRIV-002, REQ-PRIV-003, REQ-PRIV-001: whoever looks first would already have deleted something, or have told a server.
// (Scenarios 4 and 8.)
#[test]
fn a_dry_run_of_a_deletion_changes_nothing_and_asks_nobody() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let log = ssh_stand_in(&scene.sandbox);
        scene.set_url(&ssh_url(&scene.remote));
        let (session, word) = with_codeword(&scene, a, "run_1");
        session.link(a, "HEAD");
        share(a, "all");
        sync_well(a);
        quiet(b, &["fetch", "origin"]).ok();
        for repo in [a, b] {
            call_secret(repo, &word);
        }
        assert!(!take_log(&log).is_empty(), "ssh was not used");

        let look = |repo: &Repo, command: &str| -> Json {
            let before = (scene.remote.picture(), repo.store().picture());
            let files = register_files(repo);
            let args = [command, session.key.as_str(), "--dry-run"];
            let run = quiet(repo, &args);
            run.ok().says("origin").says("git.example.com").hides(&word);
            let seen = document(repo, &args, 0);
            before.0.assert_same(&scene.remote.picture());
            before.1.assert_same(&repo.store().picture());
            assert!(register_files(repo) == files, "a file of the register");
            assert_eq!(lines(&log), 0, "{command} used the network");
            assert_eq!(seen.at("isDryRun"), &Json::Bool(true));
            let origin = about(&seen, "origin");
            assert!(origin.get("result").is_none(), "{origin:?}");
            assert_silent(&seen, &[&word]);
            seen
        };
        let old = a.store().snapshot(&session.key).id;
        let scrub = look(a, "scrub");
        assert_eq!(scrub.at("snapshots").items().len(), 1);
        assert_eq!(scrub.at("snapshots.0.snapshot").text(), old);
        assert_eq!(scrub.at("snapshots.0.result").text(), "changed");
        // A clone without the transcript does not fetch it to look.
        let elsewhere = look(b, "scrub");
        assert_eq!(elsewhere.at("snapshots.0.snapshot").text(), old);
        assert_eq!(elsewhere.at("snapshots.0.result").text(), "not here");
        assert_eq!(look(b, "purge").at("here.snapshots").number(), 0);

        // The purge does what was announced.
        let announced = look(a, "purge");
        let done = document(a, &["purge", &session.key], 0);
        for key in ["session", "wasKnown", "sourceFile"] {
            assert_eq!(done.at(key), announced.at(key), "{key}");
        }
        // FORMATS §8. Only an actual removal can report that it finished.
        assert!(announced.at("here").get("isRemoved").is_none());
        assert_eq!(done.at("isDryRun"), &Json::Bool(false));
        assert_eq!(done.at("here.isRemoved"), &Json::Bool(true));
        let Json::Object(mut here) = done.at("here").clone() else {
            panic!("expected local removal details");
        };
        here.retain(|(key, _)| key != "isRemoved");
        assert_eq!(&Json::Object(here), announced.at("here"));
        let urls = |document: &Json| about(document, "origin").at("urls").clone();
        assert_eq!(urls(&done), urls(&announced));
    });
}

// REQ-PRIV-002, REQ-LEDGER-001: a deletion would take what another session says too, or a second run write a second record.
// (Scenario 5.)
#[test]
fn a_purge_takes_one_session_and_is_done_once() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let first = Session::new(&a.dir, "run_1");
        let other = Session::new(&a.dir, "run_2")
            .changed(|t| t.prompt(&first.title).response(&first.answer));
        for session in [&first, &other] {
            session.import(&scene.sandbox, a);
            session.link(a, "HEAD");
        }
        share(a, "all");
        sync_well(a);
        // By the digits of the session's ID, as everywhere.
        let digits = &e2e::session_id(&first.key)[..12];
        quiet(a, &["purge", digits]).ok();
        prune(&scene.remote);
        for store in [&a.store(), &shared] {
            other.is_on(store);
            let kept = store.snapshot(&other.key).text();
            assert!(kept.contains(&first.title) && kept.contains(&first.answer));
            assert!(store.find(&first.prompt).is_empty());
        }

        let before = (a.store().refs(), shared.refs());
        let run = quiet(a, &["purge", &first.key]);
        run.ok().says(&first.key);
        let again = document(a, &["purge", &first.key], 0);
        assert_eq!(again.at("wasKnown"), &Json::Bool(true));
        assert_eq!(again.at("here.snapshots").number(), 0);
        assert_eq!(again.at("here.bytes").number(), 0);
        assert_eq!((a.store().refs(), shared.refs()), before);
        assert_eq!(tombstones(&a.store(), &first).len(), 1);
    });
}

// REQ-PRIV-002, REQ-INST-005: a typing error would purge another session, or a name that means nothing be recorded; and a
// user who knows the key could not say "never record this one". (Scenario 5.)
#[test]
fn purge_and_scrub_refuse_what_names_no_session() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        let session = scene.linked(a, "run_1", &a.head());
        let before = (a.store().refs(), register_files(a));
        let short = &e2e::session_id(&session.key)[..7];
        for name in ["nonsense", "00000000", short, ""] {
            refused(a, &["purge", name]);
            refused(a, &["scrub", name]);
        }
        for args in [&["purge"][..], &["scrub"], &["purge", &session.key, "b:c"]] {
            refused(a, args);
        }
        // A full key that was never captured can be purged, and there is nothing of it to scrub.
        let unknown = Session::new(&a.dir, "run_7");
        refused(a, &["scrub", &unknown.key]);
        assert_eq!(a.store().refs(), before.0);
        assert!(register_files(a) == before.1, "a file of the register");

        let done = document(a, &["purge", &unknown.key], 0);
        assert_eq!(done.at("wasKnown"), &Json::Bool(false));
        assert_eq!(done.at("here.snapshots").number(), 0);
        assert!(done.at("remotes").items().is_empty(), "{done:?}");
        assert!(done.get("sourceFile").is_none(), "{done:?}");
        assert_eq!(tombstones(&a.store(), &unknown), ["whole session"]);
        unknown.import(&scene.sandbox, a);
        assert!(refs_of(&a.store(), &unknown).is_empty());
        session.is_on(&a.store());
        a.store().assert_sound();
    });
}

// REQ-PRIV-002, REQ-SYNC-005: a laptop that was closed for a week has the session and more of it, and would upload it all
// again.
#[test]
fn a_clone_that_was_offline_does_not_bring_a_purged_session_back() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
        let session = shared_session(&scene, "run_1");
        bring(b, &scene.remote, &session, true);
        share(b, "all");
        sync_well(b);
        session.grown("saidoffline").import(&scene.sandbox, b);
        quiet(b, &["allow", &session.key]).ok();
        let other = scene.linked(b, "run_2", &b.head());
        assert!(!b.store().find("saidoffline").is_empty());

        quiet(a, &["purge", &session.key]).ok();
        let result = sync_well(b);
        assert_eq!(result.at("published").text(), "done", "{result:?}");
        prune(&scene.remote);
        let words = [&session.marks()[..], &["saidoffline"]].concat();
        for store in [&shared, &b.store()] {
            assert!(refs_of(store, &session).is_empty());
            assert_nowhere(&words, &[store]);
            other.is_on(store);
        }
        // The entry of what was recorded offline did not go there either.
        assert_eq!(shared.entries(&session.key).len(), 1);
        shared.assert_sound();
    });
}

// --------------------------------------------------------------------------------------------------------------- scrub

// REQ-PRIV-003, REQ-NFR-006, REQ-LEDGER-001: a password that nobody had thought of would stay readable in the store, on the
// server or in a colleague's clone after the user has removed it. (Scenario 6.)
#[test]
fn a_value_that_was_found_later_is_removed_everywhere() {
    with_each_git(|git| {
        for from in ["source file", "stored transcript"] {
            let scene = Scene::new(git);
            let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
            let (session, word) = with_codeword(&scene, a, "run_1");
            session.link(a, "HEAD");
            share(a, "all");
            sync_well(a);
            quiet(b, &["fetch", "origin"]).ok();
            bring(b, &scene.remote, &session, false);
            for store in [&a.store(), &b.store(), &shared] {
                assert!(!store.find(&word).is_empty());
            }
            let old = a.store().snapshot(&session.key).id;

            // No rule knows the word yet: nothing is written.
            let before = (a.store().refs(), shared.refs());
            let clean = document(a, &["scrub", &session.key], 0);
            assert_eq!(clean.at("snapshots.0.result").text(), "unchanged");
            assert_eq!((a.store().refs(), shared.refs()), before);

            call_secret(a, &word);
            if from == "stored transcript" {
                std::fs::remove_file(session.file(&scene.sandbox)).unwrap();
            }
            let done = document(a, &["scrub", &session.key], 0);
            assert_silent(&done, &[&word]);
            let new = a.store().snapshot(&session.key);
            assert_eq!(done.at("snapshots").items().len(), 1, "{done:?}");
            let item = done.at("snapshots.0");
            assert_eq!(item.at("snapshot").text(), old);
            assert_eq!(item.at("result").text(), "changed");
            assert_eq!(item.at("replacedBy").text(), new.id);
            // The count of the new snapshot, not how many more there are.
            assert_eq!(
                item.at("redactions"),
                new.manifest.at("stats.redactions"),
                "{item:?}"
            );
            assert_eq!(item.at("from").text(), from);
            assert_eq!(done.get("sourceFile").is_some(), from == "source file");
            let origin = about(&done, "origin");
            assert_eq!(origin.at("result").text(), "done");
            assert_eq!(origin.at("sent"), &Json::Bool(true));

            assert_ne!(new.id, old);
            assert!(new.text().contains("The codeword is [REDACTED:literal]"));
            assert!(subjects(&a.store()).contains(&"scrub".to_string()));
            prune(&scene.remote);
            let result = sync_well(b);
            assert_eq!(result.at("arrived.sessions").number(), 1);
            assert_eq!(result.at("arrived.tombstones").number(), 1);
            assert_eq!(result.at("arrived.removedHere").number(), 1);
            for store in [&a.store(), &b.store(), &shared] {
                assert_nowhere(&[&word], &[store]);
                assert_eq!(tombstones(store, &session), [old.as_str()]);
                let entries = store.entries(&session.key);
                assert_eq!(entries.len(), 2, "the old entry stays");
                let newer = entries
                    .iter()
                    .find(|entry| entry.at("snapshot").text() == new.id)
                    .expect("an entry of the new snapshot");
                assert_eq!(newer.at("replaces").strings(), [old.as_str()]);
                store.assert_sound();
            }
            for store in [&a.store(), &shared] {
                session.is_on(store);
                assert_eq!(store.snapshot(&session.key).id, new.id);
            }
            // The other clone has what the ledger says and no older copy in its place.
            let shown = document(b, &["show", "HEAD"], 0);
            let state = shown.at("commits.0.sessions.0.transcript.state");
            assert_eq!(state.text(), "not here");

            let before = (a.store().refs(), shared.refs());
            let again = document(a, &["scrub", &session.key], 0);
            assert_eq!(again.at("snapshots.0.result").text(), "unchanged");
            assert_eq!(again.at("snapshots.0.snapshot").text(), new.id);
            assert_eq!((a.store().refs(), shared.refs()), before);
        }
    });
}

// REQ-PRIV-003, REQ-SYNC-002, REQ-PRIV-004: to remove a secret would publish a transcript where only links were agreed, or
// one that its user calls private; or the old one would stay there because nothing may be sent. (Scenario 7.)
#[test]
fn a_scrub_removes_everywhere_and_sends_only_where_it_may() {
    with_each_git(|git| {
        for case in ["ledger", "lowered to ledger", "private", "pending work"] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            let head = a.head();
            let (session, word) = with_codeword(&scene, a, "run_1");
            session.link(a, &head);
            share(a, if case == "ledger" { "ledger" } else { "all" });
            sync_well(a);
            let had = refs_of(&shared, &session).len();
            assert_eq!(had, usize::from(case != "ledger"));
            match case {
                "lowered to ledger" => share(a, "ledger"),
                "private" => drop(quiet(a, &["private", &session.key]).ok()),
                "pending work" => session.link(a, &scene.commit(a, "unpushed")),
                _ => {}
            }
            let old = a.store().snapshot(&session.key).id;
            call_secret(a, &word);

            let done = document(a, &["scrub", &session.key], 0);
            assert_eq!(done.at("snapshots.0.result").text(), "changed");
            let origin = about(&done, "origin");
            assert_eq!(origin.at("result").text(), "done", "{case}");
            assert_eq!(origin.at("sent"), &Json::Bool(false), "{case}");
            prune(&scene.remote);
            assert_eq!(tombstones(&shared, &session), [old.as_str()]);
            // Neither the old content nor the new one.
            session.is_not_on(&shared);
            assert_nowhere(&[&word], &[&shared, &a.store()]);
            session.is_on(&a.store());
            assert_eq!(links(&shared), pairs(&[(&head, &session)]));
            // Where the session's entries may not go, the tombstone goes alone (list 48).
            let entries = if case.contains("ledger") { 2 } else { 1 };
            assert_eq!(shared.entries(&session.key).len(), entries, "{case}");

            // When it may go, a `sync` takes the new one there.
            match case {
                "private" => drop(quiet(a, &["allow", &session.key]).ok()),
                "pending work" => drop(a.git(&["push", "-q", "origin", "main"])),
                _ => share(a, "all"),
            }
            sync_well(a);
            session.is_on(&shared);
            assert_eq!(shared.entries(&session.key).len(), 2, "{case}");
            assert_nowhere(&[&word], &[&shared]);
            shared.assert_sound();
        }
    });
}

// REQ-PRIV-003: a transcript that nobody can check any more would be called clean. (List 46.)
#[test]
fn a_transcript_that_cannot_be_obtained_is_removed_and_said() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (b, shared) = (&scene.b, scene.shared());
        let session = shared_session(&scene, "run_1");
        let old = scene.a.store().snapshot(&session.key).id;
        let name = session.name_of_ref();
        scene.remote.git(&["update-ref", "-d", &name]);
        // A remote that never had anything of the session is not asked, and may be away.
        let nowhere = scene.sandbox.path("nowhere");
        b.git(&["remote", "add", "unrelated", text(&nowhere)]);
        let done = document(b, &["scrub", &session.key], 0);
        assert_eq!(done.at("remotes").items().len(), 1, "{done:?}");
        assert_eq!(about(&done, "origin").at("result").text(), "done");
        let item = done.at("snapshots.0");
        assert_eq!(item.at("snapshot").text(), old);
        assert_eq!(item.at("result").text(), "removed");
        assert!(item.get("replacedBy").is_none(), "{item:?}");
        for store in [&b.store(), &shared] {
            assert_eq!(tombstones(store, &session), [old.as_str()]);
            assert_eq!(store.entries(&session.key).len(), 1);
        }
    });
}

// REQ-PRIV-003, REQ-LEDGER-001: a clone that has only the ledger would delete the one shared copy for everybody because the
// network was away for a moment. (List 46.)
#[test]
fn a_scrub_that_could_not_look_everywhere_writes_nothing() {
    with_each_git(|git| {
        for (away, holds) in [
            (&["origin", "other"][..], true),
            // One remote answers that it has none; the other might.
            (&["other"], false),
        ] {
            let scene = Scene::new(git);
            let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
            let other = scene.add_remote(a, "other");
            b.git(&["remote", "add", "other", text(&other.dir)]);
            a.git(&["push", "-q", "other", "main"]);
            let (session, word) = with_codeword(&scene, a, "run_1");
            session.link(a, "HEAD");
            for remote in ["origin", "other"] {
                quiet(a, &["share", remote, "all"]).ok();
            }
            quiet(a, &["sync"]).ok();
            for remote in ["origin", "other"] {
                quiet(b, &["fetch", remote]).ok();
            }
            if !holds {
                let name = session.name_of_ref();
                scene.remote.git(&["update-ref", "-d", &name]);
            }
            call_secret(b, &word);
            let look = || (shared.refs(), Store::of_remote(&other).refs());
            let (here, there) = (b.store().refs(), look());
            let elsewhere = |name: &str| scene.sandbox.path(&format!("{name}-elsewhere"));
            let place = |name: &str| match name {
                "origin" => scene.remote.dir.clone(),
                _ => other.dir.clone(),
            };
            for name in away {
                std::fs::rename(place(name), elsewhere(name)).unwrap();
            }

            let all = document(b, &["scrub", &session.key], 2);
            let error = all.at("error").text();
            assert!(away.iter().any(|name| error.contains(name)), "{error}");
            assert_nowhere(&[&word], &[&b.store()]);
            assert_eq!(b.store().refs(), here, "something was written");
            assert!(unfinished(b, &session).is_none());

            for name in away {
                std::fs::rename(elsewhere(name), place(name)).unwrap();
            }
            assert_eq!(look(), there, "something was sent");
            let done = document(b, &["scrub", &session.key], 0);
            assert_eq!(done.at("snapshots.0.result").text(), "changed");
        }
    });
}

// REQ-PRIV-003, REQ-SYNC-005: the value would stay on every remote until the last of them can be reached, or the remote
// that was away get the tombstone and no transcript, and those who use only that one lose it without a word. (List 59, 61.)
#[test]
fn a_scrub_that_has_the_content_does_not_wait_for_a_remote_that_is_away() {
    with_each_git(|git| {
        for by in ["scrub", "sync"] {
            let scene = Scene::new(git);
            let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
            let other = scene.add_remote(a, "other");
            b.git(&["remote", "add", "other", text(&other.dir)]);
            a.git(&["push", "-q", "other", "main"]);
            let (session, word) = with_codeword(&scene, a, "run_1");
            session.link(a, "HEAD");
            for (repo, command) in [(a, "sync"), (b, "fetch")] {
                for remote in ["origin", "other"] {
                    quiet(repo, &["share", remote, "all"]).ok();
                }
                for remote in ["origin", "other"] {
                    quiet(repo, &[command, remote]).ok();
                }
            }
            assert!(refs_of(&b.store(), &session).is_empty());
            let old = shared.snapshot(&session.key).id;
            let before = shared.refs();
            call_secret(b, &word);
            let elsewhere = scene.sandbox.path("elsewhere");
            std::fs::rename(&scene.remote.dir, &elsewhere).unwrap();

            // The other remote gives it.
            let all = document(b, &["scrub", &session.key], 2);
            assert_eq!(all.at("snapshots").items().len(), 1);
            let item = all.at("snapshots.0");
            assert_eq!(item.at("snapshot").text(), old);
            assert_eq!(item.at("result").text(), "changed", "{all:?}");
            assert_eq!(item.at("from").text(), "stored transcript");
            let new = item.at("replacedBy").text();
            assert_eq!(about(&all, "origin").at("result").text(), "unreachable");
            why(&all, "origin");
            let done = about(&all, "other");
            assert_eq!(done.at("result").text(), "done");
            assert_eq!(done.at("sent"), &Json::Bool(true));

            // Done here and on the remote that answered.
            let answered = Store::of_remote(&other);
            prune(&other);
            assert_nowhere(&[&word], &[&b.store(), &answered]);
            assert_eq!(tombstones(&b.store(), &session), [old.as_str()]);
            assert_eq!(tombstones(&answered, &session), [old.as_str()]);
            session.is_on(&answered);
            assert_eq!(answered.snapshot(&session.key).id, new);
            // The one that was away waits.
            let file = unfinished(b, &session).expect("a note of what is not finished");
            assert_eq!(file.at("kind").text(), "scrub");
            assert_eq!(file.at("remotes").items().len(), 1);
            assert_eq!(file.at("remotes.0.remote").text(), "origin");
            assert_eq!(file.at("remotes.0.last").text(), "unreachable");
            assert_eq!(standing(b, "origin").at("purging").number(), 1);
            assert_eq!(standing(b, "other").at("purging").number(), 0);

            // Until then this clone keeps the new one for it, also after a try in vain.
            let again: &[&str] = match by {
                "sync" => &["sync", "origin"],
                _ => &["scrub", &session.key],
            };
            let kept = || {
                for mark in [&session.title, &session.prompt, &session.answer] {
                    assert!(!b.store().find(mark).is_empty(), "{mark} is gone, {by}");
                }
                assert_nowhere(&[&word, &session.secret], &[&b.store()]);
            };
            kept();
            document(b, again, 2);
            kept();

            std::fs::rename(&elsewhere, &scene.remote.dir).unwrap();
            assert_eq!(shared.refs(), before);
            let done = about(&document(b, again, 0), "origin");
            if by == "scrub" {
                assert_eq!(done.at("result").text(), "done");
                assert_eq!(done.at("sent"), &Json::Bool(true));
            }
            assert!(unfinished(b, &session).is_none(), "by {by}");
            assert_eq!(standing(b, "origin").at("purging").number(), 0);
            assert_eq!(tombstones(&shared, &session), [old.as_str()]);
            prune(&scene.remote);
            assert_nowhere(&[&word], &[&shared, &answered, &b.store()]);
            session.is_on(&shared);
            assert_eq!(shared.snapshot(&session.key).id, new, "by {by}");
            // It was here only for that.
            assert!(refs_of(&b.store(), &session).is_empty(), "by {by}");
            assert_nowhere(&session.marks(), &[&b.store()]);
            shared.assert_sound();
            b.store().assert_sound();
        }
    });
}

// REQ-PRIV-003, REQ-REDACT-001: a clone that holds only the ledger would leave the value on the remote, or say that it is gone
// without having read it; and the redacted transcript would be nowhere when no remote takes it. (List 47.)
#[test]
fn a_clone_without_the_transcript_can_scrub_it() {
    with_each_git(|git| {
        for case in ["taken", "ledger", "never shared", "refused"] {
            let scene = Scene::new(git);
            let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
            let (session, word) = with_codeword(&scene, a, "run_1");
            session.link(a, "HEAD");
            share(a, "all");
            sync_well(a);
            match case {
                "never shared" => {}
                "ledger" => share(b, "ledger"),
                _ => share(b, "all"),
            }
            sync_well(b);
            assert!(refs_of(&b.store(), &session).is_empty());
            let old = shared.snapshot(&session.key).id;
            let before = shared.refs();
            call_secret(b, &word);
            if case == "refused" {
                refuse(&scene.remote, "refs/register/", "not now");
            }

            let status = if case == "refused" { 2 } else { 0 };
            let done = document(b, &["scrub", &session.key], status);
            let item = done.at("snapshots.0");
            assert_eq!(item.at("result").text(), "changed", "{done:?}");
            assert_eq!(item.at("from").text(), "stored transcript");
            let new = item.at("replacedBy").text();
            let sent = about(&done, "origin").at("sent").clone();
            assert_eq!(sent, Json::Bool(case == "taken"), "{case}");
            // What was fetched for it is not kept.
            assert_nowhere(&[&word], &[&b.store()]);
            if case == "taken" {
                assert!(refs_of(&b.store(), &session).is_empty());
                assert_nowhere(&session.marks(), &[&b.store()]);
                assert_eq!(shared.snapshot(&session.key).id, new);
            } else {
                session.is_on(&b.store());
                assert_eq!(b.store().snapshot(&session.key).id, new, "{case}");
            }
            if case == "refused" {
                assert_eq!(shared.refs(), before);
                let_in(&scene.remote);
            } else {
                assert_eq!(tombstones(&shared, &session), [old.as_str()]);
            }
            if case != "taken" {
                // It is this clone's to share now.
                share(b, "all");
                sync_well(b);
            }
            prune(&scene.remote);
            session.is_on(&shared);
            assert_eq!(shared.snapshot(&session.key).id, new, "{case}");
            assert_nowhere(&[&word], &[&shared]);
            shared.assert_sound();
            // The author's copy of the old one goes with the next sync.
            sync_well(a);
            assert_nowhere(&[&word], &[&a.store()]);
        }
    });
}

// REQ-PRIV-003, REQ-SYNC-005: the server was away while the secret was removed, and it would stay there. (Scenario 7.)
#[test]
fn a_scrub_that_a_remote_does_not_take_is_finished_later() {
    with_each_git(|git| {
        for by in ["scrub", "sync"] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            let (session, word) = with_codeword(&scene, a, "run_1");
            session.link(a, "HEAD");
            share(a, "all");
            sync_well(a);
            let before = shared.refs();
            let old = a.store().snapshot(&session.key).id;
            call_secret(a, &word);
            refuse(&scene.remote, "refs/register/", "not now");
            let all = document(a, &["scrub", &session.key], 2);
            assert_eq!(about(&all, "origin").at("result").text(), "refused");
            why(&all, "origin");
            assert_nowhere(&[&word], &[&a.store()]);
            let new = a.store().snapshot(&session.key).id;
            let file = unfinished(a, &session).expect("a note of what is not finished");
            assert_eq!(file.at("kind").text(), "scrub");
            assert_eq!(file.at("remotes.0.last").text(), "refused");
            let remote = standing(a, "origin");
            assert_eq!(remote.at("purging").number(), 1);
            assert_eq!(remote.at("error.kind").text(), "refused");
            let error = state(a, "origin", "error").expect("the scrub was refused");
            assert_eq!(error.at("kind").text(), "refused");
            assert_eq!(shared.refs(), before);

            let_in(&scene.remote);
            if by == "scrub" {
                let done = document(a, &["scrub", &session.key], 0);
                assert_eq!(done.at("snapshots.0.result").text(), "unchanged");
                assert_eq!(about(&done, "origin").at("result").text(), "done");
            } else {
                sync_well(a);
            }
            assert!(unfinished(a, &session).is_none(), "by {by}");
            prune(&scene.remote);
            assert_nowhere(&[&word], &[&shared]);
            assert_eq!(shared.snapshot(&session.key).id, new);
            assert_eq!(tombstones(&shared, &session), [old.as_str()]);
            shared.assert_sound();
            if by == "scrub" {
                still_blocked(a, &error);
                sync_well(a);
            }
            assert!(state(a, "origin", "error").is_none(), "by {by}");
        }
    });
}

// REQ-PRIV-003, REQ-PRIV-002: a session that is gone would get a new life by a new snapshot. (Scenario 8.)
#[test]
fn a_purged_session_cannot_be_scrubbed() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let session = shared_session(&scene, "run_1");
        quiet(a, &["purge", &session.key]).ok();
        let before = (a.store().refs(), shared.refs());
        refused(a, &["scrub", &session.key])
            .says("purged")
            .says("gitregister status");
        refused(a, &["scrub", &session.key, "--dry-run"]).says("purged");
        assert_eq!((a.store().refs(), shared.refs()), before);
        assert!(refs_of(&a.store(), &session).is_empty());
    });
}

// ----------------------------------------------------------------------------------------------------------- footprint

// REQ-STORE-004, REQ-PRIV-002, REQ-PRIV-003, REQ-STORE-003: a deletion would leave traces in the user's repository, or words
// in some object of some store. SHA-256, and a remote with a space and an accent. (Scenario 18.)
#[test]
fn after_deletions_no_repository_has_a_trace_of_them() {
    with_each_git(|git| {
        let scene = Scene::with(git, Format::Sha256, "a remote é.git");
        let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
        for repo in [a, b] {
            repo.register(&["init", "--no-agents"]).ok();
        }
        let (scrubbed, word) = with_codeword(&scene, a, "run_2");
        scrubbed.link(a, "HEAD");
        let stays = scene.linked(a, "run_3", &a.head());
        let purged = shared_session(&scene, "run_1");
        let all = [&purged, &scrubbed, &stays];
        for session in all {
            bring(b, &scene.remote, session, false);
        }
        let refs = [a, b].map(Repo::refs);

        quiet(a, &["purge", &purged.key]).ok().hides(&purged.title);
        call_secret(a, &word);
        quiet(a, &["scrub", &scrubbed.key]).ok().hides(&word);
        share(b, "all");
        sync_well(b);
        assert_eq!(sync(a, 0).at("published").text(), "nothing to send");
        prune(&scene.remote);

        let words = [&purged.marks()[..], &[&word]].concat();
        assert_nowhere(&words, &[&a.store(), &b.store(), &shared]);
        for store in [&a.store(), &b.store(), &shared] {
            store.assert_sound();
        }
        for (repo, refs) in [a, b].into_iter().zip(refs) {
            assert_eq!(repo.git(&["status", "--porcelain"]), "");
            assert_eq!(repo.refs(), refs);
            assert!(!refs.contains("register"), "{refs}");
            repo.git(&["fsck", "--full", "--strict"]);
        }
        let expected = [
            LEDGER.to_string(),
            scrubbed.name_of_ref(),
            stays.name_of_ref(),
        ];
        let expected: BTreeSet<String> = expected.into_iter().collect();
        assert_eq!(BTreeSet::from_iter(shared_refs(&shared)), expected);
        scene.remote.git(&["fsck", "--full", "--strict"]);
    });
}
