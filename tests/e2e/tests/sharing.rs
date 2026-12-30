//! ARCHITECTURE §9.1, "Sharing": what `share`, `fetch` and `sync` send, keep and merge, with two or three clones and bare
//! remotes. Written from the specification before the commands existed (packet M4-6a).
//!
//! What a remote holds is read with plain Git. Every run of a command also checks that the code repository is as before
//! (`e2e::scene::quiet`). "List <n>" names the entry of `docs/plan/reports/M4-6a-e2e-sharing.md` that says what was open at
//! first and what was decided (DECISIONS D50).
//!
//! Every test runs a second time with the Git named by `GITREGISTER_TEST_OLD_GIT`.

use std::collections::BTreeSet;

use e2e::scene::{
    Gate, Held, Scene, Session, a_level_says_what_goes, a_second_clone_reads, about, assert_held,
    assert_no_records, assert_said, document, let_in, lines, links, pairs, quiet, refuse, refused,
    register_files, settings, share, shared_refs, sorted, start_sync, state, sync, sync_well, why,
};
use e2e::transport::{LEDGER, logging_hooks, take_log, url, with_each_git};
use e2e::{Format, Json, Repo, Run, Store, link_record, text};

const MANUAL: &str = r#""kind":"manual","evidence":[]"#;

/// The names of the settings that `share` writes for `remote`.
fn setting(remote: &str, key: &str, value: &str) -> String {
    format!("register.{remote}.{key}={value}")
}

/// The numbers of `records` and its paths, whatever order they stand in.
fn records(remote: &Json) -> (Vec<u64>, Vec<String>) {
    let numbers = ["links", "sessions", "voids", "tombstones", "newerFormat"]
        .map(|kind| remote.at("records").at(kind).number());
    (numbers.to_vec(), sorted(remote.at("records.paths")))
}

/// Checks that a dry run announced what a later run sent: records, transcripts, rewritten refs and what is held back.
#[track_caller]
fn assert_as_announced(announced: &Json, sent: &Json) {
    assert_eq!(records(announced), records(sent));
    for list in ["transcripts", "refs", "held"] {
        assert_eq!(sorted(announced.at(list)), sorted(sent.at(list)), "{list}");
    }
}

/// The lines of a run's standard output that contain one of `words`, whatever their case.
fn lines_with(run: &Run, words: &[&str]) -> Vec<String> {
    let out = run.out();
    out.lines()
        .filter(|line| {
            let line = line.to_lowercase();
            words.iter().any(|word| line.contains(word))
        })
        .map(str::to_string)
        .collect()
}

/// The paths of the records in the ledger of a remote.
fn paths(remote: &Store) -> BTreeSet<String> {
    let mut files = remote.ledger();
    files.remove("format");
    files.into_keys().collect()
}

// --------------------------------------------------------------------------------------------------------------- share

// REQ-SYNC-001, REQ-SYNC-006: the first push after `init` would publish what the user's agent did. (Scenario 1.)
#[test]
fn nothing_is_sent_before_share() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        a.register(&["init"]).ok();
        let session = scene.linked(a, "run_1", &a.head());
        scene.push_commit(a, "work");
        // Without a name and with nothing enabled: nothing to do, and the two commands that change that (list 9).
        for command in ["sync", "fetch"] {
            quiet(a, &[command]).ok().says("fetch").says("share");
            let all = document(a, &[command], 0);
            assert!(all.at("remotes").items().is_empty(), "{all:?}");
        }
        let kept = sync(a, 0);
        assert_eq!(kept.at("published").text(), "not shared", "{kept:?}");
        assert_eq!(kept.at("level").text(), "none");
        quiet(a, &["sync", "origin"]).ok().says("share");
        quiet(a, &["sync", "origin", "--dry-run"]).ok();
        a.git(&["push", "-q", "--all", "origin"]);
        a.git(&["fetch", "-q", "origin"]);
        assert!(shared_refs(&scene.shared()).is_empty());
        session.is_not_on(&scene.shared());
    });
}

// REQ-SYNC-001: a user would agree to one address and send to another, or find a password in the output. (Scenario 2.)
#[test]
fn share_shows_every_url_and_records_the_choice() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        let password = "hunter2hunter2";
        let base = format!("https://ada:{password}@git.example.com/group/");
        a.git(&["config", &format!("url.{base}.insteadOf"), "team:"]);
        a.git(&["remote", "add", "team", "team:code.git"]);
        // Git fetches from the first of two URLs, and with a push URL of its own it pushes to neither (list 26).
        let mirror = "https://mirror.example.com/code.git";
        a.git(&["remote", "set-url", "--add", "team", mirror]);
        let push = "ssh://git@push.example.com/code.git";
        a.git(&["remote", "set-url", "--push", "team", push]);
        scene.linked(a, "run_1", &a.head());
        assert!(settings(a).is_empty());

        let run = quiet(a, &["share", "team", "ledger"]);
        run.ok()
            .says("git.example.com/group/code.git")
            .says("mirror.example.com/code.git")
            .says("push.example.com/code.git")
            .says("ledger")
            .hides(password)
            .hides("ada")
            .hides("git@");
        // Who can read it there, and that it cannot be taken back: the same words in every run (list 28).
        run.says("read").says("cannot");
        let readers = lines_with(&run, &["read", "cannot"]);
        let again = quiet(a, &["share", "team", "ledger"]);
        assert_eq!(lines_with(&again, &["read", "cannot"]), readers);
        let out = run.out();
        let last = out.trim_end().lines().last().unwrap_or_default();
        assert!(last.contains("gitregister sync --dry-run team"), "{last}");
        let read = a.git_register(&["share", "team"]).ok().out();
        let last = read.trim_end().lines().last().unwrap_or_default();
        assert!(last.contains("git register sync --dry-run team"), "{last}");
        let enabled = [
            setting("team", "fetch", "true"),
            setting("team", "share", "ledger"),
        ];
        assert_eq!(settings(a), enabled);

        let shown = document(a, &["share", "team", "ledger"], 0);
        assert_eq!(shown.at("remote").text(), "team");
        assert_eq!(shown.at("level").text(), "ledger");
        assert_eq!(shown.at("result").text(), "unchanged");
        assert!(shown.get("commits").is_none());
        let web = "https://git.example.com/group/code.git";
        assert_eq!(shown.at("urls.fetch").strings(), [web, mirror]);
        let shown_push = "ssh://push.example.com/code.git";
        assert_eq!(shown.at("urls.push").strings(), [shown_push]);

        // What was shown is kept as Git resolved it, for the owner's eyes only (FORMATS §6).
        let consent = state(a, "team", "consent").expect("the consent");
        assert_eq!(consent.at("level").text(), "ledger");
        let web = format!("{base}code.git");
        assert_eq!(consent.at("fetch").strings(), [&web, mirror]);
        assert_eq!(consent.at("push").strings(), [push]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = a.register_dir().join("state/remotes/team/consent");
            let mode = std::fs::metadata(path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "others can read the consent: {mode:o}");
        }

        // The third setting is there when it was asked for.
        let shown = document(a, &["share", "team", "all", "--commits", "origin"], 0);
        assert_eq!(shown.at("result").text(), "shared");
        assert_eq!(shown.at("commits").text(), "origin");
        assert_eq!(
            settings(a),
            [
                setting("team", "commits", "origin"),
                setting("team", "fetch", "true"),
                setting("team", "share", "all"),
            ]
        );
        // It stays when a later run does not name it, and is what is shown and agreed (list 24).
        let shown = document(a, &["share", "team", "ledger"], 0);
        assert_eq!(shown.at("commits").text(), "origin");
        assert!(settings(a).contains(&setting("team", "commits", "origin")));
        let consent = state(a, "team", "consent").expect("the consent");
        assert_eq!(consent.at("commits").text(), "origin");
    });
}

// REQ-SYNC-001: a user who only asks would have shared.
#[test]
fn share_without_a_level_only_shows() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        scene.linked(a, "run_1", &a.head());
        let run = quiet(a, &["share", "origin"]);
        run.ok()
            .says(text(&scene.remote.dir))
            .says("share origin ledger")
            .says("share origin all");
        let shown = document(a, &["share", "origin"], 0);
        assert_eq!(shown.at("result").text(), "not shared");
        assert_eq!(shown.at("level").text(), "none");
        assert!(settings(a).is_empty());
        assert!(state(a, "origin", "consent").is_none());
        quiet(a, &["sync", "origin"]).ok();
        assert!(shared_refs(&scene.shared()).is_empty());

        // In a clone that has no store: looking makes none, a level does (list 23).
        let b = &scene.b;
        quiet(b, &["share", "origin"]).ok();
        assert!(!b.store().exists(), "a look made the store");
        share(b, "ledger");
        assert!(b.store().exists());
        assert_eq!(sync_well(b).at("published").text(), "nothing to send");
    });
}

// REQ-SYNC-001, REQ-INST-005: a typing error would enable something, or say nothing.
#[test]
fn share_and_sync_refuse_what_they_do_not_know() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        scene.linked(a, "run_1", &a.head());
        for args in [
            &["share"][..],
            &["share", "nowhere", "ledger"],
            &["share", "origin", "everything"],
            &["share", "origin", "all", "--commits", "nowhere"],
            &["fetch", "nowhere"],
            &["sync", "nowhere"],
            // Both act on one remote, which has to be named (list 31).
            &["sync", "--accept"],
            &["sync", "--restore"],
            &["sync", "--accept", "--restore", "origin"],
        ] {
            refused(a, args);
        }
        assert!(settings(a).is_empty());
    });
}

// REQ-SYNC-001, REQ-SYNC-002: a level that somebody wrote into the configuration would send what the user never saw, or a
// lower one would be ignored. (List 7 and 8.)
#[test]
fn a_level_in_the_configuration_cannot_replace_share() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, key) = (&scene.a, "register.origin.share");
        let first = scene.linked(a, "run_1", &a.head());
        a.git(&["config", key, "all"]);
        // Without any consent first, then above the one that was given.
        for agreed in ["none", "ledger"] {
            if agreed != "none" {
                share(a, agreed);
                a.git(&["config", key, "all"]);
            }
            let all = document(a, &["sync", "origin"], 2);
            let result = about(&all, "origin");
            assert_eq!(result.at("published").text(), "share again", "{result:?}");
            assert_eq!(result.at("changed").items().len(), 1);
            assert_eq!(result.at("changed").strings(), ["level"]);
            assert_eq!(result.at("level").text(), agreed);
            assert!(why(&all, "origin").contains("share"));
            assert!(shared_refs(&scene.shared()).is_empty());
        }

        share(a, "all");
        a.git(&["config", key, "ledger"]);
        let sent = sync_well(a);
        assert_eq!(sent.at("level").text(), "ledger");
        assert_eq!(links(&scene.shared()), pairs(&[(&a.head(), &first)]));
        first.is_not_on(&scene.shared());
    });
}

// REQ-SYNC-001: the remote's name would point to another server, and the records go there unseen. (Scenario 12.)
#[test]
fn a_changed_url_needs_share_again() {
    with_each_git(|git| {
        for push_only in [false, true] {
            let scene = Scene::new(git);
            let a = &scene.a;
            let first = scene.linked(a, "run_1", &a.head());
            share(a, "ledger");
            let path = text(&scene.remote.dir);
            let mut args = vec!["remote", "set-url", "origin", path];
            if push_only {
                args.insert(2, "--push");
            }
            a.git(&args);
            let all = document(a, &["sync", "origin"], 2);
            let result = about(&all, "origin");
            assert_eq!(result.at("published").text(), "share again", "{result:?}");
            assert_eq!(result.at("changed").strings(), ["urls"]);
            let run = quiet(a, &["sync"]);
            run.status(2);
            assert!(assert_said(&run, &["origin"], &["origin"]).contains("share"));
            assert!(shared_refs(&scene.shared()).is_empty());

            // Everything that is not as agreed is named, in one order (list 18).
            a.git(&["config", "register.origin.share", "all"]);
            a.git(&["config", "register.origin.commits", "origin"]);
            let result = sync(a, 2);
            let changed = result.at("changed").strings();
            assert_eq!(changed, ["urls", "level", "commits"]);
            a.git(&["config", "register.origin.share", "ledger"]);
            a.git(&["config", "--unset", "register.origin.commits"]);

            // Without a level: the one that was agreed.
            let shown = document(a, &["share", "origin"], 0);
            assert_eq!(shown.at("level").text(), "ledger");
            assert_eq!(shown.at("result").text(), "shared");
            sync_well(a);
            assert_eq!(links(&scene.shared()), pairs(&[(&a.head(), &first)]));
        }
    });
}

// REQ-SYNC-001, REQ-SYNC-009: who fetches over https and pushes over ssh could not share, or would not hear that the two
// have to be one repository. (List 2.)
#[test]
fn a_push_url_of_its_own_is_allowed_and_share_says_what_it_must_be() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let path = text(&scene.remote.dir);
        a.git(&["remote", "set-url", "--push", "origin", path]);
        let words = ["one repository"];
        let said = lines_with(quiet(a, &["share", "origin", "all"]).ok(), &words);
        assert_eq!(said.len(), 1, "{said:?}");
        let said = lines_with(quiet(b, &["share", "origin", "all"]).ok(), &words);
        assert!(said.is_empty(), "there is one URL only: {said:?}");
        let session = scene.linked(a, "run_1", &a.head());
        assert_eq!(sync_well(a).at("published").text(), "done");
        session.is_on(&scene.shared());
        let again = sync_well(a);
        assert_eq!(again.at("fetched").text(), "unchanged");
        assert_eq!(again.at("published").text(), "nothing to send");
    });
}

// REQ-SYNC-001, REQ-LEDGER-005, REQ-INST-005: somebody who fetches from the project and pushes to a fork would read that a
// history is gone, and look for the cause in the wrong place. (List 2.)
#[test]
fn a_push_url_of_another_repository_is_named_when_the_ledger_is_missing() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        let fork = scene
            .sandbox
            .clone_of(&scene.remote, "fork.git", &["--bare"]);
        a.git(&["remote", "set-url", "--push", "origin", &url(&fork.dir)]);
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        assert_eq!(sync_well(a).at("published").text(), "done");
        assert_eq!(
            links(&Store::of_remote(&fork)),
            pairs(&[(&a.head(), &session)])
        );
        let all = document(a, &["sync", "origin"], 2);
        assert_eq!(about(&all, "origin").at("fetched").text(), "missing");
        let cause = why(&all, "origin").to_lowercase();
        for word in ["url", "fetch", "push"] {
            assert!(cause.contains(word), "no {word}: {cause}");
        }
        assert!(shared_refs(&scene.shared()).is_empty());
    });
}

// REQ-SYNC-001, REQ-LEDGER-005: the project moved to a new server, and the records would stay behind, or the one check that
// notices a replaced history would go at that moment. (Scenario 12, list 3.)
#[test]
fn a_project_that_moved_takes_its_records_with_restore() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        let head = a.head();
        let first = scene.linked(a, "run_1", &head);
        share(a, "all");
        sync_well(a);
        let (before, trusted) = (scene.shared().refs(), state(a, "origin", "trusted"));

        let moved = scene.sandbox.bare("moved.git", scene.format);
        let new_url = url(&moved.dir);
        a.git(&["remote", "set-url", "origin", &new_url]);
        a.git(&["push", "-q", "origin", "main"]);
        let shared = Store::of_remote(&moved);
        // Until the user has agreed to the new place, `--restore` sends nothing either (list 5 and 31).
        for args in [&["sync", "origin"][..], &["sync", "--restore", "origin"]] {
            let all = document(a, args, 2);
            why(&all, "origin");
            assert!(shared_refs(&shared).is_empty(), "sent without a consent");
        }
        quiet(a, &["share", "origin"])
            .ok()
            .says("sync --restore origin");
        assert_eq!(state(a, "origin", "trusted"), trusted);

        let second = scene.linked(a, "run_2", &head);
        let all = document(a, &["sync", "origin"], 2);
        let result = about(&all, "origin");
        assert_eq!(result.at("fetched").text(), "missing", "{result:?}");
        assert_eq!(result.at("published").text(), "not tried");
        assert!(why(&all, "origin").contains("--restore"));
        assert!(shared_refs(&shared).is_empty());

        let restored = document(a, &["sync", "--restore", "origin"], 0);
        assert_eq!(about(&restored, "origin").at("published").text(), "done");
        assert_eq!(links(&shared), pairs(&[(&head, &first), (&head, &second)]));
        for session in [&first, &second] {
            session.is_on(&shared);
        }
        // The old history goes on in the new place, and the old place is as it was.
        moved.git(&["merge-base", "--is-ancestor", &before[LEDGER], LEDGER]);
        assert_eq!(scene.shared().refs(), before);
        assert_eq!(sync_well(a).at("published").text(), "nothing to send");
    });
}

// REQ-SYNC-001, REQ-SYNC-002: a user who takes the consent back would go on sending, or lose what others use. (Scenario
// 13, list 5.)
#[test]
fn share_none_stops_and_removes_nothing() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let first = scene.linked(a, "run_1", &a.head());
        share(a, "all");
        sync_well(a);
        let before = shared.refs();
        let stopped = document(a, &["share", "origin", "none"], 0);
        assert_eq!(stopped.at("result").text(), "stopped");
        assert_eq!(stopped.at("level").text(), "none");
        assert!(settings(a).contains(&setting("origin", "share", "none")));
        assert!(state(a, "origin", "consent").is_none());

        let second = scene.linked(a, "run_2", &a.head());
        first.grown("later").import(&scene.sandbox, a);
        let kept = sync_well(a);
        assert_eq!(kept.at("published").text(), "not shared");
        quiet(a, &["sync"]).ok();
        assert_eq!(shared.refs(), before);
        first.is_on(&shared);
        second.is_not_on(&shared);

        scene.remote.git(&["update-ref", "-d", LEDGER]);
        let all = document(a, &["sync", "--restore", "origin"], 2);
        why(&all, "origin");
        assert!(shared.ledger_head().is_none(), "sent without a consent");
    });
}

// ------------------------------------------------------------------------------------------------------ what is selected

// REQ-SYNC-002, REQ-REDACT-001, REQ-STORE-002, REQ-PRIV-005: transcripts would go where only links were agreed, or a secret
// with them. (Scenario 3.)
#[test]
fn a_level_decides_what_goes() {
    with_each_git(|git| a_level_says_what_goes(&Scene::new(git)));
}

// REQ-SYNC-002: a reader would find a transcript that no ledger entry describes, when a push stops half way. (Scenario 3.)
#[test]
fn a_transcript_goes_after_its_entry() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        let log = scene.sandbox.path("received.log");
        let hooks = scene.remote.dir.join("hooks");
        logging_hooks(&hooks, &["post-receive"], &log);
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "all");
        sync_well(a);
        let received = take_log(&log);
        let entry = received.find(LEDGER).expect("the ledger");
        let transcript = received.find(&session.name_of_ref()).expect("the session");
        assert!(entry < transcript, "{received}");
    });
}

// REQ-SYNC-004, REQ-SYNC-003: colleagues would see work that its author has not shown yet, or never get it. (Scenario 4.)
#[test]
fn the_link_of_an_unpushed_commit_waits_for_the_push() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let head = a.head();
        let public = scene.linked(a, "run_1", &head);
        a.git(&["checkout", "-q", "-b", "topic"]);
        let commit = scene.commit(a, "topic");
        let waiting = scene.linked(a, "run_2", &commit);
        share(a, "all");
        let sent = sync_well(a);
        assert_eq!(links(&shared), pairs(&[(&head, &public)]));
        assert!(shared.entries(&waiting.key).is_empty());
        waiting.is_not_on(&shared);
        let expected = [
            (Held::Link(&commit, &waiting), "unpublished", Some(1)),
            (Held::Session(&waiting), "unpublished", Some(1)),
        ];
        assert_held(a, &sent, &expected);
        quiet(a, &["sync", "origin"]).ok().says("unpublished");

        a.git(&["push", "-q", "origin", "topic"]);
        let sent = sync_well(a);
        assert_eq!(sent.at("records.links").number(), 1, "{sent:?}");
        assert!(sent.at("held").items().is_empty(), "{sent:?}");
        let both = pairs(&[(&head, &public), (&commit, &waiting)]);
        assert_eq!(links(&shared), both);
        waiting.is_on(&shared);
        shared.assert_sound();
    });
}

// REQ-SYNC-004, REQ-PRIV-004: a transcript that already tells of unpushed work would be sent with the pushed part.
// (Scenario 4.)
#[test]
fn a_session_with_unpushed_work_keeps_its_newer_transcript() {
    with_each_git(|git| {
        for allow in [false, true] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            let head = a.head();
            let early = scene.linked(a, "run_1", &head);
            share(a, "all");
            sync_well(a);
            let before = shared.refs();

            let commit = scene.commit(a, "next");
            let late = early.grown("aboutnextwork");
            late.import(&scene.sandbox, a);
            late.link(a, &commit);
            let sent = sync_well(a);
            assert_eq!(shared.refs(), before, "{sent:?}");
            let link = || (Held::Link(&commit, &late), "unpublished", Some(1));
            let session = (Held::Session(&late), "pending work", Some(1));
            assert_held(a, &sent, &[link(), session]);

            if allow {
                // The transcript may go now. The link of the commit that nobody has still waits.
                quiet(a, &["allow", &late.key]).ok();
                assert_held(a, &sync_well(a), &[link()]);
                assert_eq!(links(&shared), pairs(&[(&head, &early)]));
            } else {
                a.git(&["push", "-q", "origin", "main"]);
                sync_well(a);
                let both = pairs(&[(&head, &early), (&commit, &late)]);
                assert_eq!(links(&shared), both);
            }
            // The newer snapshot has taken the place of the older one, whose entry stays.
            late.is_on(&shared);
            assert_eq!(shared.find("aboutnextwork").len(), 1);
            assert_eq!(shared.entries(&late.key).len(), 2);
            shared.assert_sound();
        }
    });
}

// REQ-SYNC-004: work that a release tag publishes would stay behind, and work of a branch that the remote no longer has
// would be sent because the clone remembers it.
#[test]
fn what_the_remote_advertises_now_decides() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        a.git(&["checkout", "-q", "--detach"]);
        let tagged = scene.commit(a, "tagged");
        a.git(&["tag", "-a", "-m", "Two", "v2"]);
        a.git(&["push", "-q", "origin", "v2"]);
        let released = scene.linked(a, "run_1", &tagged);

        a.git(&["checkout", "-q", "-b", "gone", "main"]);
        let gone = scene.push_commit(a, "gone");
        let withdrawn = scene.linked(a, "run_2", &gone);
        scene.remote.git(&["update-ref", "-d", "refs/heads/gone"]);
        assert!(a.refs().contains("refs/remotes/origin/gone"));

        share(a, "all");
        let sent = sync_well(a);
        assert_eq!(links(&shared), pairs(&[(&tagged, &released)]));
        released.is_on(&shared);
        withdrawn.is_not_on(&shared);
        let expected = [
            (Held::Link(&gone, &withdrawn), "unpublished", Some(1)),
            (Held::Session(&withdrawn), "unpublished", Some(1)),
        ];
        assert_held(a, &sent, &expected);
    });
}

// REQ-SYNC-004, REQ-SYNC-003: a colleague pushed since this clone last fetched, and what this clone recorded about commits
// that have long been published would stay behind without a word. (List 29 and 35.)
#[test]
fn a_clone_that_is_behind_says_what_waits_and_sends_it_after_a_fetch() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
        let head = b.head();
        let session = scene.linked(b, "run_1", &head);
        scene.push_commit(a, "newer");
        share(b, "all");
        let kept = sync_well(b);
        assert_eq!(kept.at("published").text(), "nothing to send");
        assert_eq!(kept.at("headsNotHere").number(), 1, "{kept:?}");
        let expected = [
            (Held::Link(&head, &session), "unpublished", Some(1)),
            (Held::Session(&session), "unpublished", Some(1)),
        ];
        assert_held(b, &kept, &expected);
        assert!(shared_refs(&shared).is_empty());
        quiet(b, &["sync", "origin"]).ok().says("git fetch");

        b.git(&["fetch", "-q", "origin"]);
        let sent = sync_well(b);
        assert_eq!(sent.at("headsNotHere").number(), 0, "{sent:?}");
        assert_eq!(links(&shared), pairs(&[(&head, &session)]));
        session.is_on(&shared);
    });
}

// REQ-SYNC-004, REQ-LINEAGE-001: an amended commit that nobody will ever see would hold a session back for ever, or be
// published.
#[test]
fn a_commit_that_was_amended_away_is_neither_sent_nor_waited_for() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let old = scene.commit(a, "work");
        let session = scene.linked(a, "run_1", &old);
        a.git(&["commit", "-q", "--amend", "-m", "Better words"]);
        let new = a.head();
        assert_ne!(new, old);
        session.link(a, &new);
        a.git(&["push", "-q", "origin", "main"]);
        share(a, "all");
        let sent = sync_well(a);
        assert_eq!(links(&shared), pairs(&[(&new, &session)]));
        session.is_on(&shared);
        let link = (Held::Link(&old, &session), "unpublished", Some(1));
        assert_held(a, &sent, &[link]);
    });
}

// REQ-PRIV-004, REQ-SYNC-003: a session that its user calls private would be shared. (Scenario 6.)
#[test]
fn a_private_session_stays_until_it_is_allowed() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let head = a.head();
        let session = scene.linked(a, "run_1", &head);
        quiet(a, &["private", &session.key]).ok();
        share(a, "all");
        let sent = sync_well(a);
        let private = || {
            [
                (Held::Link(&head, &session), "private", None),
                (Held::Session(&session), "private", None),
            ]
        };
        assert_held(a, &sent, &private());
        assert!(shared_refs(&shared).is_empty(), "{sent:?}");
        session.is_not_on(&shared);

        // Another session is not held back by it, and nothing on the remote names the private one.
        let other = scene.linked(a, "run_2", &head);
        assert_held(a, &sync_well(a), &private());
        assert_eq!(links(&shared), pairs(&[(&head, &other)]));
        assert!(shared.find(&session.key).is_empty());

        quiet(a, &["allow", &session.key]).ok();
        sync_well(a);
        assert_eq!(links(&shared), pairs(&[(&head, &session), (&head, &other)]));
        session.is_on(&shared);

        // What was published before does not carry later content with it.
        quiet(a, &["private", &session.key]).ok();
        let before = shared.refs();
        session.grown("saidinprivate").import(&scene.sandbox, a);
        sync_well(a);
        assert_eq!(shared.refs(), before);
        assert!(shared.find("saidinprivate").is_empty());
    });
}

// REQ-PRIV-004: a session that also worked in another project would be shown to the readers of this one.
#[test]
fn a_session_of_mixed_scope_waits_for_allow() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let elsewhere = scene.sandbox.path("elsewhere/plan.txt");
        let session = Session::new(&a.dir, "run_1").changed(|t| t.edit(&elsewhere));
        session.import(&scene.sandbox, a);
        session.link(a, "HEAD");
        share(a, "all");
        let sent = sync_well(a);
        let expected = [
            (Held::Link(&a.head(), &session), "mixed scope", None),
            (Held::Session(&session), "mixed scope", None),
        ];
        assert_held(a, &sent, &expected);
        assert!(shared_refs(&shared).is_empty());
        quiet(a, &["allow", &session.key]).ok();
        sync_well(a);
        session.is_on(&shared);
        assert_eq!(links(&shared).len(), 1);
    });
}

// REQ-SYNC-003: the user would agree to a list and send something else, or change something by looking. (Scenario 5.)
#[test]
fn a_dry_run_announces_exactly_what_is_sent() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let head = a.head();
        let goes = scene.linked(a, "run_1", &head);
        let private = scene.linked(a, "run_2", &head);
        quiet(a, &["private", &private.key]).ok();
        let commit = scene.commit(a, "unpushed");
        let waits = scene.linked(a, "run_3", &commit);
        share(a, "all");

        // Looks without a change: at the remote, in the refs of the store, in the state files and the log.
        let look = |expected_refs: &[String]| -> Json {
            let before = (scene.remote.picture(), a.store().refs(), register_files(a));
            let first = document(a, &["sync", "origin", "--dry-run"], 0);
            assert_eq!(first.at("isDryRun"), &Json::Bool(true));
            let run = quiet(a, &["sync", "--dry-run"]);
            run.ok().says(text(&scene.remote.dir));
            let second = document(a, &["sync", "origin", "--dry-run"], 0);
            assert_eq!(second, first, "a look changed the next one");
            before.0.assert_same(&scene.remote.picture());
            assert_eq!(a.store().refs(), before.1);
            assert!(register_files(a) == before.2, "a file of the register");
            assert_eq!(shared_refs(&shared), expected_refs);
            let result = about(&first, "origin");
            for path in result.at("records.paths").items() {
                run.says(path.text().split('/').nth(2).unwrap());
            }
            result
        };
        let announced = look(&[]);
        assert_eq!(announced.at("published").text(), "not sent");
        let expected = [
            (Held::Link(&head, &private), "private", None),
            (Held::Session(&private), "private", None),
            (Held::Link(&commit, &waits), "unpublished", Some(1)),
            (Held::Session(&waits), "unpublished", Some(1)),
        ];
        assert_held(a, &announced, &expected);
        assert_eq!(announced.at("transcripts").items().len(), 1);
        let sent = sync_well(a);
        assert_as_announced(&announced, &sent);
        let on_remote: BTreeSet<String> = sorted(sent.at("records.paths"))
            .iter()
            .map(|path| path.trim_matches('"').to_string())
            .collect();
        assert_eq!(paths(&shared), on_remote, "the paths of the records");
        goes.is_on(&shared);

        // A ref that is only cleaned: transcripts no longer go, and the one that is there was replaced (list 34).
        share(a, "ledger");
        goes.grown("later").import(&scene.sandbox, a);
        let announced = look(&[LEDGER.to_string(), goes.name_of_ref()]);
        let expected = format!(r#"{{"action":"deleted","session":{}}}"#, goes.named());
        let expected = Json::parse(&expected).unwrap().canonical();
        assert_eq!(sorted(announced.at("refs")), [expected]);
        assert_as_announced(&announced, &sync_well(a));
        assert_eq!(shared_refs(&shared), [LEDGER]);
        assert_eq!(shared.entries(&goes.key).len(), 2);

        // Nothing is left to send, and a look says so (list 19).
        let announced = look(&[LEDGER.to_string()]);
        assert_eq!(announced.at("published").text(), "nothing to send");
        assert_no_records(&announced);
    });
}

// REQ-SYNC-003, REQ-CAPTURE-009: an agent ended a moment ago and its event still waits; the list would lack the transcript
// that the next run then sends. (List 22.)
#[test]
fn a_dry_run_takes_in_what_waits() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let (session, agent) = Session::for_queue(&scene.sandbox, a);
        session.link(a, "HEAD");
        share(a, "all");
        let event = session.leave_event(&agent, a);
        assert!(a.store().entries(&session.key).is_empty());

        let announced = about(&document(a, &["sync", "origin", "--dry-run"], 0), "origin");
        assert!(!event.exists(), "the event still waits");
        let snapshot = a.store().snapshot(&session.key).id;
        assert!(shared_refs(&shared).is_empty(), "a look sent something");
        assert_eq!(announced.at("published").text(), "not sent");
        assert_eq!(announced.at("records.sessions").number(), 1);
        assert_eq!(announced.at("transcripts").items().len(), 1);
        let listed = announced.at("transcripts.0.snapshot").text();
        assert_eq!(listed, snapshot);
        assert_as_announced(&announced, &sync_well(a));
        session.is_on(&shared);
    });
}

// REQ-SYNC-002, REQ-SYNC-004: a team that keeps transcripts behind tighter access would find them beside the code, or could
// not use a repository without code at all. (Scenario 7.)
#[test]
fn links_beside_the_code_and_transcripts_elsewhere() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let archive = scene.add_remote(a, "archive");
        let vault = Store::of_remote(&archive);
        let head = a.head();
        let session = scene.linked(a, "run_1", &head);
        let commit = scene.commit(a, "unpushed");
        let waits = scene.linked(a, "run_2", &commit);
        share(a, "ledger");
        quiet(a, &["share", "archive", "all", "--commits", "origin"]).ok();
        let all = document(a, &["sync"], 0);
        for (name, level, transcripts) in [("origin", "ledger", 0), ("archive", "all", 1)] {
            let result = about(&all, name);
            assert_eq!(result.at("level").text(), level);
            assert_eq!(result.at("published").text(), "done", "{result:?}");
            assert_eq!(result.at("transcripts").items().len(), transcripts);
        }
        for remote in [&shared, &vault] {
            assert_eq!(links(remote), pairs(&[(&head, &session)]));
            waits.is_not_on(remote);
        }
        session.is_not_on(&shared);
        session.is_on(&vault);
        vault.assert_sound();
        // The archive got no code.
        assert_eq!(archive.refs().lines().count(), 1 + 2);
        assert!(archive.git_run(&["cat-file", "-e", &head]).status != Some(0));

        a.git(&["push", "-q", "origin", "main"]);
        quiet(a, &["sync"]).ok();
        waits.is_not_on(&shared);
        waits.is_on(&vault);
        assert_eq!(links(&shared), links(&vault));
    });
}

// REQ-PRIV-005, REQ-NFR-006: a title, a file name or a commit's subject would be readable for everyone who sees the links.
#[test]
fn shared_records_hold_no_free_text() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let commit = scene.push_commit(a, "secretplan");
        let session = Session::new(&a.dir, "run_1").changed(|t| {
            t.header("version", "one two")
                .edit(&a.dir.join("secretplan.txt"))
        });
        session.import(&scene.sandbox, a);
        session.link(a, &commit);
        a.register(&["unlink", "HEAD~1", &session.key]).ok();
        share(a, "ledger");
        sync_well(a);
        session.is_not_on(&shared);
        let ledger = shared.ledger();
        assert!(ledger.len() >= 3, "{:?}", ledger.keys());
        for (path, bytes) in ledger.iter().filter(|(path, _)| *path != "format") {
            let record = Json::parse(std::str::from_utf8(bytes).unwrap()).unwrap();
            for word in record.strings() {
                assert!(!word.contains(char::is_whitespace), "{path}: {word:?}");
                assert!(!word.contains("secretplan"), "{path}: {word:?}");
                assert!(!word.contains(text(&a.dir)), "{path}: {word:?}");
            }
        }
        // The commits name no person and have a word for a message, which `assert_sound` checks.
        shared.assert_sound();
        let what = "--format=%an|%ae|%cn|%s";
        assert_eq!(
            scene.remote.git(&["log", what, LEDGER]),
            "gitregister|gitregister@localhost|gitregister|publish"
        );
    });
}

// ------------------------------------------------------------------------------------------------------- several clones

// REQ-SYNC-007, REQ-SYNC-006, REQ-STORE-002: a reader would have to share to see links, or would send their own by looking.
// (Scenario 8.)
#[test]
fn a_second_clone_reads_with_fetch_alone() {
    with_each_git(|git| a_second_clone_reads(&Scene::new(git)));
}

// REQ-SYNC-007: a colleague who looks before anybody shared would get an error.
#[test]
fn a_remote_without_a_ledger_is_no_failure() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let b = &scene.b;
        let result = about(&document(b, &["fetch", "origin"], 0), "origin");
        assert_eq!(result.at("fetched").text(), "no ledger");
        assert!(result.get("error").is_none(), "{result:?}");
        assert!(shared_refs(&scene.shared()).is_empty());
        assert!(settings(b).is_empty(), "nothing was merged");

        // Naming a remote to `sync` is enough to read it from then on, and a look is not (list 25).
        let a = &scene.a;
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        sync_well(a);
        quiet(b, &["sync", "origin", "--dry-run"]).ok();
        assert!(settings(b).is_empty(), "a look changed the configuration");
        assert!(links(&b.store()).is_empty(), "a look merged");
        let result = sync_well(b);
        assert_eq!(result.at("fetched").text(), "merged");
        assert_eq!(result.at("published").text(), "not shared");
        assert_eq!(settings(b), [setting("origin", "fetch", "true")]);
        assert_eq!(links(&b.store()), pairs(&[(&b.head(), &session)]));
    });
}

/// Both clones sync once more, and then all three have the same links, and the store and the remote are in order.
#[track_caller]
fn all_have(scene: &Scene, expected: &[(&str, &Session)]) {
    for repo in [&scene.a, &scene.b] {
        sync_well(repo);
    }
    let stores = [scene.shared(), scene.a.store(), scene.b.store()];
    for store in &stores {
        assert_eq!(links(store), pairs(expected));
        store.assert_sound();
    }
}

// REQ-SYNC-005, REQ-LEDGER-002: the later of two colleagues would lose their records or have to know Git to repair it.
// (Scenario 9.)
#[test]
fn a_clone_that_publishes_between_the_look_and_the_sync() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let head = a.head();
        let mine = scene.linked(a, "run_1", &head);
        let theirs = scene.linked(b, "run_2", &head);
        share(a, "all");
        share(b, "all");
        let look = || about(&document(a, &["sync", "origin", "--dry-run"], 0), "origin");
        let announced = look();
        assert_eq!(announced.at("fetched").text(), "no ledger");
        sync_well(b);
        // A second look says what a run would say has arrived, and merges nothing (list 20).
        let refs = a.store().refs();
        let second = look();
        assert_eq!(a.store().refs(), refs);
        let sent = sync_well(a);
        assert_as_announced(&announced, &sent);
        assert_as_announced(&second, &sent);
        assert_eq!(sent.at("fetched").text(), "merged");
        assert_eq!(sent.at("arrived.links").number(), 1);
        for key in ["fetched", "arrived"] {
            assert_eq!(second.at(key), sent.at(key), "{key}");
        }
        all_have(&scene, &[(&head, &mine), (&head, &theirs)]);
        mine.is_on(&scene.shared());
        theirs.is_on(&scene.shared());
    });
}

// REQ-SYNC-005, REQ-LEDGER-002, REQ-STORE-003: the same while both push at once: the first has looked and waits inside its
// push. (Scenario 9.)
#[test]
fn two_clones_that_publish_at_once_both_succeed() {
    with_each_git(|git| {
        for format in [Format::Sha1, Format::Sha256] {
            let scene = Scene::with(git, format, "remote.git");
            let (a, b) = (&scene.a, &scene.b);
            let head = a.head();
            let first = scene.linked(a, "run_0", &head);
            share(a, "all");
            sync_well(a);

            let mine = scene.linked(a, "run_1", &head);
            let theirs = scene.linked(b, "run_2", &head);
            share(b, "all");
            let gate = Gate::new(&scene.sandbox, &scene.remote);
            let slow = start_sync(a);
            gate.wait();
            let fast = sync(b, 0);
            assert_eq!(fast.at("published").text(), "done");
            gate.open();
            let run = slow.wait();
            run.ok();
            let slow = about(&run.json(), "origin");
            assert_eq!(slow.at("published").text(), "done", "{slow:?}");
            let tries = slow.at("tries").number();
            assert!((2..=5).contains(&tries), "{tries} tries");
            let all = [(&*head, &first), (&*head, &mine), (&*head, &theirs)];
            assert_eq!(links(&scene.shared()), pairs(&all));
            all_have(&scene, &all);
            for session in [&first, &mine, &theirs] {
                session.is_on(&scene.shared());
            }
        }
    });
}

// REQ-SYNC-005, REQ-LEDGER-002, REQ-SYNC-006: what was recorded on a train would be lost or refused later. (Scenario 14.)
#[test]
fn a_clone_that_was_offline_merges_later() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let head = a.head();
        share_after_first_record(&scene, b);
        let elsewhere = scene.sandbox.path("away.git");

        // The other clone works while this one has no network, and this one records and tries in vain.
        let one = scene.linked(a, "run_1", &head);
        share(a, "all");
        sync_well(a);
        std::fs::rename(&scene.remote.dir, &elsewhere).unwrap();
        let two = scene.linked(b, "run_2", &head);
        let all = document(b, &["sync", "origin"], 2);
        let result = about(&all, "origin");
        assert_eq!(result.at("fetched").text(), "unreachable");
        assert_eq!(result.at("published").text(), "not tried");
        why(&all, "origin");
        let own = links(&b.store());
        std::fs::rename(&elsewhere, &scene.remote.dir).unwrap();
        let three = scene.linked(a, "run_3", &head);
        sync_well(a);
        assert_eq!(links(&b.store()), own);

        let sent = sync_well(b);
        assert_eq!(sent.at("arrived.links").number(), 2, "{sent:?}");
        assert_eq!(sent.at("published").text(), "done");
        let zero = Session::new(&b.dir, "run_0");
        let all = [
            (&*head, &zero),
            (&*head, &one),
            (&*head, &two),
            (&*head, &three),
        ];
        all_have(&scene, &all);
        for (_, session) in all {
            session.is_on(&scene.shared());
        }
    });
}

/// Lets `repo` record the session `run_0`, share it and sync.
#[track_caller]
fn share_after_first_record(scene: &Scene, repo: &Repo) {
    scene.linked(repo, "run_0", &repo.head());
    share(repo, "all");
    sync_well(repo);
}

// REQ-SYNC-003, REQ-LEDGER-001: a correction would stay on the machine where it was made.
#[test]
fn a_withdrawal_reaches_the_other_clone() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        sync_well(a);
        quiet(b, &["fetch", "origin"]).ok();
        quiet(b, &["show", "HEAD"]).ok().says(&session.key);
        a.register(&["unlink", "HEAD", &session.key]).ok();
        let sent = sync_well(a);
        assert_eq!(sent.at("records.voids").number(), 1, "{sent:?}");
        let result = about(&document(b, &["fetch"], 0), "origin");
        assert_eq!(result.at("arrived.voids").number(), 1, "{result:?}");
        quiet(b, &["show", "HEAD"]).ok().hides(&session.key);
        // Nothing was removed: the link is there beside its withdrawal (the ledger only grows).
        assert_eq!(links(&scene.shared()).len(), 1);
    });
}

// REQ-SYNC-009, REQ-STORE-003, REQ-STORE-005: a long session, a SHA-256 repository, and a remote in a directory with a space
// and an accent. Each breaks tools that quote, count or wait for a pipe wrongly.
#[test]
fn a_large_session_in_a_sha256_repository_with_an_unusual_path() {
    with_each_git(|git| {
        let scene = Scene::with(git, Format::Sha256, "a remote é.git");
        let (a, b) = (&scene.a, &scene.b);
        a.write("a file é.txt", "x\n");
        let commit = scene.push_commit(a, "more");
        let session = Session::new(&a.dir, "run_1").changed(|t| {
            let file = a.dir.join("a file é.txt");
            t.edit(&file).grow_to(10 * 1024 * 1024)
        });
        session.import(&scene.sandbox, a);
        session.link(a, &commit);
        share(a, "all");
        let sent = sync_well(a);
        let bytes = sent.at("transcripts.0.bytes").number();
        assert!(bytes >= 10 * 1024 * 1024, "{bytes}");
        session.is_on(&scene.shared());
        assert_eq!(
            scene.shared().snapshot(&session.key).transcript,
            a.store().snapshot(&session.key).transcript
        );
        scene.shared().assert_sound();
        b.git(&["pull", "-q", "origin", "main"]);
        quiet(b, &["fetch", "origin"]).ok();
        let own = scene.linked(b, "run_2", &commit);
        share(b, "all");
        sync_well(b);
        all_have(&scene, &[(&commit, &session), (&commit, &own)]);
    });
}

// ---------------------------------------------------------------------------------------- refusals, and a changed history

// REQ-SYNC-005: a user without the right to push would be asked again and again, or never told. (Scenario 10, list 32.)
#[test]
fn a_refusal_is_said_once_remembered_and_tried_again_by_hand() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        let log = refuse(&scene.remote, "refs/register/", "no registers here");
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "all");
        let run = quiet(a, &["sync", "origin"]);
        run.status(2);
        let said = run.all().matches("no registers here").count();
        assert_eq!(said, 1, "{}", run.describe());
        assert_said(&run, &["origin"], &["origin"]);
        // A refused ref is pushed once more, and no third time (ARCHITECTURE §5.5).
        let tried = lines(&log);
        assert!((1..=2).contains(&tried), "{tried} pushes");
        let error = state(a, "origin", "error").expect("a remembered refusal");
        assert_eq!(error.at("kind").text(), "refused");
        assert!(error.at("words").text().contains("no registers here"));

        let all = document(a, &["sync", "origin"], 2);
        let result = about(&all, "origin");
        assert_eq!(result.at("published").text(), "refused");
        // Nothing was sent (list 21).
        assert_no_records(&result);
        assert!(result.at("transcripts").items().is_empty(), "{result:?}");
        why(&all, "origin");
        assert!(lines(&log) > tried, "the second sync did not try");
        assert!(shared_refs(&scene.shared()).is_empty());

        let_in(&scene.remote);
        sync_well(a);
        assert!(state(a, "origin", "error").is_none(), "still remembered");
        session.is_on(&scene.shared());
    });
}

// REQ-SYNC-005, REQ-QUERY-009: nobody would see that sharing has stopped working. (Scenario 10, list 4.)
#[test]
fn status_shows_a_remembered_refusal() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        refuse(&scene.remote, "refs/register/", "no registers here");
        scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        quiet(a, &["sync", "origin"]).status(2);
        let status = about(&document(a, &["status"], 0), "origin");
        assert_eq!(status.at("error.kind").text(), "refused", "{status:?}");
        assert!(status.at("error.at").text().ends_with('Z'));
        assert_eq!(status.at("level").text(), "ledger");
        assert_eq!(status.at("consent").text(), "stands");
        quiet(a, &["status"]).ok().says("origin").says("refused");

        let_in(&scene.remote);
        sync_well(a);
        let status = about(&document(a, &["status"], 0), "origin");
        assert!(status.get("error").is_none(), "{status:?}");
    });
}

// REQ-SYNC-005, REQ-SYNC-002: a server that takes the ledger and no transcripts: the links would be lost with them, or the
// user hear that all is done.
#[test]
fn a_refused_transcript_leaves_its_entry() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        refuse(&scene.remote, "refs/register/sessions/", "no transcripts");
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "all");
        let all = document(a, &["sync", "origin"], 2);
        let result = about(&all, "origin");
        assert_eq!(result.at("published").text(), "refused");
        // The ledger was taken, the transcript was not.
        assert_eq!(result.at("records.links").number(), 1, "{result:?}");
        assert!(result.at("transcripts").items().is_empty(), "{result:?}");
        why(&all, "origin");
        assert_eq!(links(&scene.shared()), pairs(&[(&a.head(), &session)]));
        session.is_not_on(&scene.shared());
        let error = state(a, "origin", "error").expect("a remembered refusal");
        assert_eq!(error.at("ref").text(), session.name_of_ref());
        let_in(&scene.remote);
        let sent = sync_well(a);
        assert!(sent.at("records.paths").items().is_empty(), "{sent:?}");
        session.is_on(&scene.shared());
    });
}

/// Checks that `sync` and `fetch` report the history of `origin` as `what`, and touch nothing.
#[track_caller]
fn assert_history_is(repo: &Repo, scene: &Scene, what: &str) {
    let (remote, ledger) = (scene.shared().refs(), repo.store().refs());
    let all = document(repo, &["sync", "origin"], 2);
    let result = about(&all, "origin");
    assert_eq!(result.at("fetched").text(), what, "{result:?}");
    assert_eq!(result.at("published").text(), "not tried", "{result:?}");
    why(&all, "origin");
    let error = state(repo, "origin", "error").expect("a remembered problem");
    assert_eq!(error.at("kind").text(), what);
    let all = document(repo, &["fetch", "origin"], 2);
    assert_eq!(about(&all, "origin").at("fetched").text(), what);
    assert_eq!(scene.shared().refs(), remote, "something was sent");
    assert_eq!(repo.store().refs(), ledger, "something was merged");
}

// REQ-LEDGER-005, REQ-SYNC-006: a mirror push deletes the shared records, and the next clone would start an empty ledger
// over them. (Scenario 11.)
#[test]
fn a_missing_ledger_is_reported_and_restored() {
    with_each_git(|git| {
        for by_mirror in [false, true] {
            let scene = Scene::new(git);
            let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
            let head = a.head();
            let mine = scene.linked(a, "run_1", &head);
            share(a, "all");
            sync_well(a);
            let theirs = scene.linked(b, "run_2", &head);
            share(b, "all");
            sync_well(b);
            sync_well(a);
            let before = shared.refs();
            if by_mirror {
                a.git(&["push", "-q", "--mirror", "origin"]);
            } else {
                // Only the refs of this clone's knowledge are its own to bring back: the other transcript stays.
                for name in [LEDGER, &mine.name_of_ref()] {
                    scene.remote.git(&["update-ref", "-d", name]);
                }
            }
            assert!(shared.ledger_head().is_none());
            assert_history_is(a, &scene, "missing");
            quiet(a, &["sync", "origin"])
                .status(2)
                .says("--restore")
                .says("--accept");

            quiet(a, &["sync", "--restore", "origin"]).ok();
            let after = shared.refs();
            // As it was, not a new history (list 6).
            assert_eq!(after.get(LEDGER), before.get(LEDGER));
            assert_eq!(
                after.get(&mine.name_of_ref()),
                before.get(&mine.name_of_ref())
            );
            assert!(state(a, "origin", "error").is_none());
            // The clone of the other session's author brings its transcript back.
            all_have(&scene, &[(&head, &mine), (&head, &theirs)]);
            mine.is_on(&shared);
            theirs.is_on(&shared);
        }
    });
}

// REQ-LEDGER-005: a ledger that somebody replaced would be merged in silence, or stop a team for ever. (Scenario 11.)
#[test]
fn a_replaced_ledger_waits_for_accept() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let head = a.head();
        let mine = scene.linked(a, "run_1", &head);
        share(a, "ledger");
        sync_well(a);
        scene.remote.git(&["update-ref", "-d", LEDGER]);
        let foreign = Session::new(&a.dir, "run_9");
        shared.add_records(&[link_record(&head, &foreign.key, 1_766_430_000, MANUAL)]);
        let replacement = shared.ledger_head().unwrap();
        assert_history_is(a, &scene, "replaced");
        quiet(a, &["sync", "origin"]).status(2).says("--accept");

        quiet(a, &["sync", "--accept", "origin"]).ok();
        let both = pairs(&[(&head, &mine), (&head, &foreign)]);
        assert_eq!(links(&shared), both);
        assert_eq!(links(&a.store()), both);
        // Published on top of what is there, which nobody loses.
        let descends = ["merge-base", "--is-ancestor", &replacement, LEDGER];
        scene.remote.git(&descends);
        shared.assert_sound();
        assert_eq!(sync_well(a).at("published").text(), "nothing to send");
    });
}

// REQ-LEDGER-005: the owner of a remote deleted the ledger on purpose, and there would be no way on but to bring it back.
#[test]
fn a_missing_ledger_can_be_accepted() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let mine = scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        sync_well(a);
        scene.remote.git(&["update-ref", "-d", LEDGER]);
        quiet(a, &["sync", "--accept", "origin"]).ok();
        assert_eq!(links(&shared), pairs(&[(&a.head(), &mine)]));
        // A new start: a ledger whose first commit has no parent.
        let roots = ["rev-list", "--count", LEDGER];
        assert_eq!(scene.remote.git(&roots), "1");
        sync_well(a);
    });
}

// REQ-LEDGER-005, REQ-SYNC-005, REQ-INST-005: a run that was interrupted could not be repeated word for word. (List 31.)
#[test]
fn accept_and_restore_with_nothing_to_do_are_a_plain_sync() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, shared) = (&scene.a, scene.shared());
        let head = a.head();
        let mut sessions = vec![scene.linked(a, "run_0", &head)];
        share(a, "all");
        sync_well(a);
        let plain = quiet(a, &["sync", "origin"]);
        for (name, option) in [("run_1", "--accept"), ("run_2", "--restore")] {
            let run = quiet(a, &["sync", option, "origin"]);
            run.ok();
            let more = |line: &&str| !plain.all().contains(line.trim());
            let all = run.all();
            let said: Vec<&str> = all.lines().filter(more).collect();
            assert!(!said.is_empty(), "{option} says nothing of its own");

            let before = shared.ledger_head().unwrap();
            sessions.push(scene.linked(a, name, &head));
            let result = about(&document(a, &["sync", option, "origin"], 0), "origin");
            assert_eq!(result.at("fetched").text(), "unchanged");
            assert_eq!(result.at("published").text(), "done", "{result:?}");
            let expected: Vec<(&str, &Session)> =
                sessions.iter().map(|session| (&*head, session)).collect();
            assert_eq!(links(&shared), pairs(&expected));
            let descends = ["merge-base", "--is-ancestor", &before, LEDGER];
            scene.remote.git(&descends);
        }
    });
}

// REQ-SYNC-001, REQ-LEDGER-005: `--restore` would send without a consent, or fail where nothing has to be restored. (List
// 40.)
#[test]
fn restore_without_a_consent_is_a_plain_sync_where_a_ledger_is() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b, shared) = (&scene.a, &scene.b, scene.shared());
        let theirs = scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        sync_well(a);
        let before = shared.refs();
        let restore = ["sync", "--restore", "origin"];

        // Never shared: the plain run reads and ends with 0.
        let mine = scene.linked(b, "run_2", &b.head());
        let result = about(&document(b, &restore, 0), "origin");
        assert_eq!(result.at("fetched").text(), "merged");
        assert_eq!(result.at("published").text(), "not shared");
        assert_eq!(links(&b.store()).len(), 2);
        assert!(!b.store().entries(&theirs.key).is_empty());
        mine.is_not_on(&shared);

        // Shared, and then another URL: the plain run ends with 2.
        share(b, "ledger");
        b.git(&["remote", "set-url", "origin", text(&scene.remote.dir)]);
        let all = document(b, &restore, 2);
        let result = about(&all, "origin");
        assert_eq!(result.at("published").text(), "share again");
        assert_eq!(result.at("changed").strings(), ["urls"]);
        assert_eq!(shared.refs(), before, "sent without a consent");
    });
}

// REQ-SYNC-006, REQ-NFR-008, REQ-LEDGER-005: what a broken or hostile client pushed would become part of every clone.
#[test]
fn an_invalid_ledger_is_not_merged_and_does_not_stop_the_others() {
    with_each_git(|git| {
        for removes in [false, true] {
            let scene = Scene::new(git);
            let (a, shared) = (&scene.a, scene.shared());
            let other = scene.add_remote(a, "other");
            a.git(&["push", "-q", "other", "main"]);
            let head = a.head();
            let first = scene.linked(a, "run_1", &head);
            for remote in ["origin", "other"] {
                quiet(a, &["share", remote, "ledger"]).ok();
            }
            quiet(a, &["sync"]).ok();
            let (path, bytes) = link_record(&head, "my-agent:run_9", 1_766_430_000, MANUAL);
            let change = if removes {
                // The new commit descends from the old one and lacks one of its records.
                (shared.records("links")[0].0.clone(), None)
            } else {
                // One digit of the hash in the path is another one.
                let last = if path.ends_with('0') { "1" } else { "0" };
                (format!("{}{last}", &path[..path.len() - 1]), Some(bytes))
            };
            shared.change(LEDGER, "records", &[change]);
            assert_history_is(a, &scene, "invalid");

            let second = scene.linked(a, "run_2", &head);
            let all = document(a, &["sync"], 2);
            assert_eq!(about(&all, "other").at("published").text(), "done");
            assert_eq!(
                links(&Store::of_remote(&other)),
                pairs(&[(&head, &first), (&head, &second)])
            );
        }
    });
}

// REQ-SYNC-006, REQ-STORE-001: the state of two remotes would run together, or a remote's records replace the local ones.
#[test]
fn each_remote_has_a_place_of_its_own_in_the_store() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        sync_well(a);
        b.git(&["remote", "add", "again", &url(&scene.remote.dir)]);
        let own = scene.linked(b, "run_2", &b.head());
        let before = b.store().ledger_head().unwrap();
        for remote in ["origin", "again"] {
            quiet(b, &["fetch", remote]).ok();
        }
        let refs = b.store().refs();
        let ledger = scene.shared().ledger_head().unwrap();
        for remote in ["origin", "again"] {
            assert_eq!(
                refs[&format!("refs/register/remotes/{remote}/ledger")],
                ledger
            );
            let trusted = state(b, remote, "trusted").expect("what was accepted");
            assert_eq!(trusted.at("commit").text(), ledger);
        }
        let head = b.head();
        assert_eq!(
            links(&b.store()),
            pairs(&[(&head, &session), (&head, &own)])
        );
        for earlier in [&before, &ledger] {
            b.store()
                .git(&["merge-base", "--is-ancestor", earlier, LEDGER]);
        }
        b.store().assert_sound();
    });
}
