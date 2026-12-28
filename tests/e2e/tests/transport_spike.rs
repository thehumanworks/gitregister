//! What plain Git does for each thing that ARCHITECTURE §5.5 "Transport" and DECISIONS D18 rely on (packet M4-0).
//!
//! Nothing of gitregister runs here. Each test states one fact with the commands of §5.5, and its first line names the
//! requirement that rests on it. That tag is inside the test and not above it on purpose: `req-trace.sh` counts a tag
//! above a test as a test of the product, and these are none.
//!
//! Where Git does not do what the architecture says, the test states what Git does instead. Those tests carry the words
//! NOT AS WRITTEN, and the packet's report has them first.
//!
//! With `GITREGISTER_TEST_OLD_GIT=<absolute path of a git program>` every test runs a second time with that Git.

use std::collections::BTreeSet;
use std::path::Path;

use e2e::transport::{
    Call, Field, LEDGER, code_has, logging_hooks, push_leased, pushed, pushed_one, refusal,
    register_commit, script, store_has, take_log, url, value, with_each_git,
};
use e2e::{Format, Repo, Run, Started, text};

const SESSION: &str = "refs/register/sessions/ab/abcdef";

/// The settings that keep hooks of the configuration from running (Git 2.54 and later).
const NO_CONFIG_HOOKS: [&str; 2] = [
    "hook.pre-push.enabled=false",
    "hook.reference-transaction.enabled=false",
];

/// The start of a push of a register commit to the ledger of `origin`, without a lease (ARCHITECTURE §5.5, step 6).
fn start_ledger_push(repo: &Repo, commit: &str) -> Started {
    Call::push(repo).start(&["origin", &to_ledger(commit)])
}

#[track_caller]
fn push_ledger(repo: &Repo, commit: &str) -> Run {
    start_ledger_push(repo, commit).wait()
}

fn to_ledger(commit: &str) -> String {
    format!("{commit}:{LEDGER}")
}

/// Makes a register commit in the store of `repo` and puts it on the remote as the ledger.
#[track_caller]
fn publish(repo: &Repo, note: &str, parents: &[&str]) -> String {
    let commit = register_commit(repo, note, parents);
    push_ledger(repo, &commit).ok();
    commit
}

/// The objects of a repository, counted.
fn count(repo: &Repo) -> String {
    repo.git(&["count-objects", "-v"])
}

/// Checks that the store of `repo` alone has a register commit with its history, trees and files.
#[track_caller]
fn assert_store_has_all(repo: &Repo, commit: &str) {
    let store = repo.store();
    let listed = store.git(&["rev-list", "--objects", "--no-object-names", commit]);
    let found = store.git_run(&["cat-file", "--batch-check"], listed.as_bytes());
    found.ok().hides("missing");
    assert_eq!(found.out().lines().count(), listed.lines().count());
}

/// Runs `action` and checks that `repo` is the same afterwards: every file outside `register/` with its size and time,
/// the refs, the configuration and the number of objects.
#[track_caller]
fn unchanged<T>(repo: &Repo, action: impl FnOnce() -> T) -> T {
    let before = (repo.picture(), repo.refs(), count(repo));
    let result = action();
    before.0.assert_same(&repo.picture());
    assert_eq!((before.1, before.2), (repo.refs(), count(repo)));
    result
}

// ------------------------------------------------------------------------------------------ 1. fetch into the store

fn a_fetch_writes_only_to_the_store(git: Option<&Path>, format: Format) {
    let field = Field::new(git, format);
    let b = &field.b;
    let first = publish(&field.a, "one", &[]);
    unchanged(b, || {
        let run = Call::fetch(b).run(&["origin", LEDGER]);
        run.ok();
        assert!(run.all().is_empty(), "{}", run.describe());
    });
    assert!(!b.git_dir().join("FETCH_HEAD").exists());
    assert_ne!(b.git_run(&["cat-file", "-e", &first]).status, Some(0));
    assert_store_has_all(b, &first);
    assert!(b.store().refs().is_empty(), "the fetch wrote a ref");

    // A second fetch brings only what is new, and one of a ref that the remote does not have is an error.
    let second = publish(&field.a, "two", &[&first]);
    unchanged(b, || Call::fetch(b).run(&["origin", LEDGER]).ok().status);
    assert_store_has_all(b, &second);
    Call::fetch(b)
        .run(&["origin", SESSION])
        .refused(128)
        .says(&format!("couldn't find remote ref {SESSION}"));
}

#[test]
fn fact_01_a_fetch_writes_only_to_the_store() {
    // REQ-SYNC-009, REQ-SYNC-006
    with_each_git(|git| a_fetch_writes_only_to_the_store(git, Format::Sha1));
}

#[test]
fn fact_01_a_fetch_leaves_out_of_the_store_what_the_code_repository_has() {
    // REQ-SYNC-009. NOT AS WRITTEN: "the fetch writes objects to the store". It writes those that the code repository
    // does not have, and says nothing about the others.
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let b = &field.b;
        let ledger = publish(&field.a, "one", &[]);

        // One file of the register that is also a file of the project.
        b.write("same.txt", "same bytes");
        b.commit("A file");
        let session = register_commit(&field.a, "same bytes", &[]);
        push_leased(&field.a, &session, SESSION, "").ok();
        Call::fetch(b).run(&["origin", SESSION]).ok();
        let blob = b.git(&["rev-parse", "HEAD:same.txt"]);
        assert!(store_has(b, &session), "the commit is there");
        assert!(!store_has(b, &blob), "the store lacks one file of it");

        // All of the ledger, after a plain fetch of it by hand.
        b.git(&["fetch", "-q", "origin", LEDGER]);
        Call::fetch(b).run(&["origin", LEDGER]).ok();
        assert!(!store_has(b, &ledger), "the store has nothing of it");

        // What a fetch does that keeps the pack as it arrives. `--refetch` is of Git 2.36.
        let run = Call::fetch(b)
            .config("fetch.unpackLimit=1")
            .run(&["origin", SESSION]);
        run.ok();
        assert!(
            !store_has(b, &blob),
            "a commit that is there is not asked for"
        );
        let run = Call::fetch(b).config("fetch.unpackLimit=1").run(&[
            "--refetch",
            "origin",
            LEDGER,
            SESSION,
        ]);
        if run.err().contains("unknown option") {
            run.status(129);
        } else {
            run.ok();
            assert_store_has_all(b, &ledger);
            assert_store_has_all(b, &session);
        }
    });
}

/// Fetches `name` into a new and empty store of `repo`, with settings and more options of `git fetch`, and tells whether
/// that store then has all of `commit`.
#[track_caller]
fn fills_an_empty_store(
    field: &Field,
    repo: &Repo,
    (name, commit): (&str, &str),
    settings: &[&str],
) -> bool {
    std::fs::remove_dir_all(repo.register_dir()).expect("a store");
    field.add_store(repo);
    let call = settings
        .iter()
        .fold(Call::fetch(repo), |call, setting| call.config(setting));
    call.run(&["origin", name]).ok();
    let all = field
        .remote
        .git(&["rev-list", "--objects", "--no-object-names", commit]);
    all.lines().all(|object| store_has(repo, object))
}

const KEEP_THE_PACK: &str = "fetch.unpackLimit=1";
const OFFER_NOTHING: &str = "fetch.negotiationAlgorithm=noop";
const NO_REFS_OF_THE_CODE: &str = "core.alternateRefsCommand=true";

#[test]
fn fact_01_what_fills_the_store_when_the_code_has_the_same_file_or_directory() {
    // REQ-SYNC-009, REQ-NFR-009. `fetch.unpackLimit=1` alone is enough in a full clone. In a shallow clone it is not: the
    // remote knows which files the clone's commit has, and does not send them.
    with_each_git(|git| {
        for share_directory in [false, true] {
            let field = Field::new(git, Format::Sha1);
            let a = &field.a;
            let session = register_commit(a, "same bytes", &[]);
            push_leased(a, &session, SESSION, "").ok();
            let wanted = (SESSION, session.as_str());
            let b = &field.b;
            b.write("data/note", "same bytes");
            b.write("more.txt", "more of the same");
            if share_directory {
                b.write("data/format", e2e::transport::LEDGER_FORMAT);
            }
            b.commit("The same");
            let tree = a
                .store()
                .git(&["rev-parse", &format!("{session}^{{tree}}")]);
            assert_eq!(b.git(&["rev-parse", "HEAD:data"]) == tree, share_directory);

            // While the remote does not know the commit of the code, and when it does.
            for _ in 0..2 {
                assert!(!fills_an_empty_store(&field, b, wanted, &[]));
                assert!(fills_an_empty_store(&field, b, wanted, &[KEEP_THE_PACK]));
                b.git(&["push", "-q", "origin", "main"]);
            }

            let shallow = field.clone_with("shallow", &["--depth=1"]);
            let fills =
                |settings: &[&str]| fills_an_empty_store(&field, &shallow, wanted, settings);
            assert!(!fills(&[]));
            assert!(!fills(&[KEEP_THE_PACK]), "the shallow clone");
            assert!(!fills(&[OFFER_NOTHING]), "without the pack");
            assert!(fills(&[KEEP_THE_PACK, OFFER_NOTHING]));

            // From then on `--negotiation-tip` can offer the commit that the store has. That alone is not enough either: Git
            // also offers the refs of an alternate, and that is the code repository. This setting makes it offer none.
            let next = register_commit(a, "more of the same", &[&session]);
            let tip = format!("--negotiation-tip={session}");
            for (setting, complete) in [("x.y=z", false), (NO_REFS_OF_THE_CODE, true)] {
                field.remote.git(&["update-ref", SESSION, &session]);
                let first = [KEEP_THE_PACK, OFFER_NOTHING];
                assert!(fills_an_empty_store(&field, &shallow, wanted, &first));
                push_leased(a, &next, SESSION, &session).ok();
                Call::fetch(&shallow)
                    .config(KEEP_THE_PACK)
                    .config(setting)
                    .run(&[&tip, "origin", SESSION])
                    .ok();
                let new = shallow
                    .store()
                    .git_run(&["rev-list", "--objects", "--quiet", &next], b"");
                assert_eq!(new.status == Some(0), complete, "with {setting}");
            }
            assert_store_has_all(&shallow, &next);
        }
    });
}

#[test]
fn fact_01_what_fills_the_store_when_the_code_has_a_commit_of_the_register() {
    // REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, b) = (&field.a, &field.b);
        let mut last = publish(a, "0", &[]);
        for note in ["1", "2", "3", "4"] {
            last = publish(a, note, &[&last]);
        }
        // An earlier ledger, under a ref of the code repository.
        b.git(&["fetch", "-q", "origin", "refs/register/*:refs/kept/*"]);
        let older = last;
        let ledger = publish(a, "5", &[&older]);
        let wanted = (LEDGER, ledger.as_str());
        assert!(!fills_an_empty_store(&field, b, wanted, &[KEEP_THE_PACK]));
        let both = [KEEP_THE_PACK, OFFER_NOTHING];
        assert!(fills_an_empty_store(&field, b, wanted, &both));

        // Once the store is complete, `--negotiation-tip` offers its own last ledger and nothing of the code. The store
        // then gets what is new, and only that.
        let packed = || -> u64 {
            let counted = b.store().git(&["count-objects", "-v"]);
            let line = counted.lines().find_map(|l| l.strip_prefix("in-pack: "));
            line.expect("a count").parse().expect("a number")
        };
        let before = packed();
        assert_eq!(
            before, 19,
            "six commits with a tree and a file, and `format`"
        );
        let next = publish(a, "6", &[&ledger]);
        let tip = format!("--negotiation-tip={ledger}");
        Call::fetch(b)
            .config(KEEP_THE_PACK)
            .config(NO_REFS_OF_THE_CODE)
            .run(&[&tip, "origin", LEDGER])
            .ok();
        assert_store_has_all(b, &next);
        let new = packed() - before;
        assert!((3..=5).contains(&new), "{new} objects came");

        // When the code repository has the wanted commit itself, nothing is asked for, whatever the settings are.
        b.git(&["fetch", "-q", "origin", LEDGER]);
        let wanted = (LEDGER, next.as_str());
        assert!(!fills_an_empty_store(&field, b, wanted, &both));
        // It is all on this machine then. The store can pack it from there and keep the pack, with any Git.
        let store = format!("--git-dir={}", text(&b.store().path));
        let mut pack = b.env.command("git", &b.register_dir());
        pack.args([&store, "pack-objects", "--revs", "--stdout", "-q"])
            .env(
                "GIT_ALTERNATE_OBJECT_DIRECTORIES",
                b.common_dir().join("objects"),
            );
        let pack = Started::new(pack, format!("{next}\n").as_bytes()).wait();
        let kept = b
            .store()
            .git_run(&["index-pack", "--stdin"], &pack.ok().stdout);
        kept.ok();
        assert_store_has_all(b, &next);
    });
}

// ------------------------------------------------------------------------------------- 2. push through an alternate

fn a_push_sends_a_commit_that_only_the_store_has(git: Option<&Path>, format: Format) {
    let field = Field::new(git, format);
    let a = &field.a;
    let commit = register_commit(a, "one", &[]);
    assert_ne!(a.git_run(&["cat-file", "-e", &commit]).status, Some(0));
    let run = unchanged(a, || push_ledger(a, &commit));
    let line = pushed_one(run.ok());
    assert_eq!(
        (line.flag, line.refs, line.summary),
        ('*', to_ledger(&commit), "[new reference]".to_string())
    );
    assert_eq!(value(&field.remote, LEDGER), Some(commit.clone()));
    field
        .remote
        .git(&["fsck", "--strict", "--connectivity-only"]);

    // The next one goes forward; the same one again is a success that changes nothing.
    let next = register_commit(a, "two", &[&commit]);
    let line = pushed_one(unchanged(a, || push_ledger(a, &next)).ok());
    assert_eq!((line.flag, line.reason.as_str()), (' ', ""));
    let line = pushed_one(push_ledger(a, &next).ok());
    assert_eq!((line.flag, line.summary.as_str()), ('=', "[up to date]"));
}

#[test]
fn fact_02_a_push_sends_a_commit_that_only_the_store_has() {
    // REQ-SYNC-009
    with_each_git(|git| a_push_sends_a_commit_that_only_the_store_has(git, Format::Sha1));
}

#[test]
fn fact_02_a_push_writes_a_ref_into_the_code_repository_when_a_fetch_mapping_covers_the_register() {
    // REQ-STORE-004, REQ-SYNC-009. NOT AS WRITTEN: "changes nothing in the code repository" is not true of a push. With a
    // `remote.<name>.fetch` that maps `refs/register/*`, Git updates the tracking ref after the push. The ref then names a
    // commit that only the store has, and Git commands over all refs fail.
    with_each_git(|git| {
        for (mapping, tracking) in [
            (
                "+refs/register/*:refs/remotes/origin/register/*",
                "refs/remotes/origin/register/ledger",
            ),
            ("+refs/*:refs/all/*", "refs/all/register/ledger"),
        ] {
            let field = Field::new(git, Format::Sha1);
            let a = &field.a;
            a.git(&["log", "--all", "--oneline"]);
            a.git(&["config", "--add", "remote.origin.fetch", mapping]);
            let commit = publish(a, "one", &[]);
            assert_eq!(value(a, tracking), Some(commit.clone()));
            assert!(!code_has(a, &commit));
            assert_eq!(a.git_run(&["log", "--all", "--oneline"]).status, Some(128));
            assert_eq!(a.git_run(&["gc", "--quiet"]).status, Some(128));

            // Neither an empty mapping nor one that excludes the register, given for the one command, prevents it.
            for setting in [
                "remote.origin.fetch=",
                "remote.origin.fetch=^refs/register/*",
            ] {
                a.git(&["update-ref", "-d", tracking]);
                let next = register_commit(a, setting, &[&commit]);
                field.remote.git(&["update-ref", LEDGER, &commit]);
                Call::push(a)
                    .config(setting)
                    .run(&["origin", &to_ledger(&next)])
                    .ok();
                assert_eq!(value(a, tracking), Some(next), "with {setting}");
            }

            // The fetch has `--refmap=` against this, and it works.
            let b = &field.b;
            b.git(&["config", "--add", "remote.origin.fetch", mapping]);
            unchanged(b, || Call::fetch(b).run(&["origin", LEDGER]).ok().status);
        }
    });
}

#[test]
fn fact_02_an_ext_remote_gets_the_object_variables_and_breaks() {
    // REQ-SYNC-009. NOT AS WRITTEN: ARCHITECTURE §9.1 has `ext::` as the stand-in for ssh. Git clears the variables for
    // the other end of a path or `file://` remote, but not for the program of an `ext::` one. That program sees the store,
    // so it leaves out the objects that it finds there.
    // A sandbox allows no way but a path.
    let allowed = ("GIT_ALLOW_PROTOCOL", "file:ext");
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, b, remote) = (&field.a, &field.b, &field.remote);
        for repo in [a, b] {
            let command = format!("ext::git %s {}", text(&remote.dir));
            repo.git(&["remote", "add", "ext", &command]);
        }
        let commit = register_commit(a, "one", &[]);
        let push = Call::push(a).variable(allowed.0, allowed.1);
        let run = push.run(&["ext", &to_ledger(&commit)]);
        assert_eq!(pushed_one(run.ok()).flag, '*', "the push says it worked");
        assert!(!code_has(remote, &commit), "the remote has the commit");
        assert_ne!(
            remote.git_run(&["fsck", "--connectivity-only"]).status,
            Some(0)
        );

        remote.git(&["update-ref", "-d", LEDGER]);
        push_ledger(a, &commit).ok();
        let look = Call::look(b).variable(allowed.0, allowed.1);
        look.run(&["ext", LEDGER]).ok().says(&commit);
        Call::fetch(b)
            .variable(allowed.0, allowed.1)
            .run(&["ext", LEDGER])
            .refused(128)
            .says("not our ref");
    });
}

// --------------------------------------------------------------------------- 3. a session ref is a compare-and-swap

fn a_session_ref_is_a_compare_and_swap(git: Option<&Path>, format: Format) {
    let field = Field::new(git, format);
    let (a, remote) = (&field.a, &field.remote);
    let [one, two, three] = ["one", "two", "three"].map(|note| register_commit(a, note, &[]));
    let stale = "[rejected] (stale info)";
    let on_remote = || value(remote, SESSION);

    // Create.
    assert_eq!(pushed_one(push_leased(a, &one, SESSION, "").ok()).flag, '*');
    let run = push_leased(a, &two, SESSION, "");
    assert_eq!(refusal(&run), stale);
    assert!(pushed(&run)[0].done);
    assert_eq!(pushed_one(&run).refs, format!("{two}:{SESSION}"));
    assert_eq!(on_remote(), Some(one.clone()));

    // Replace, also where the remote refuses what is not a fast-forward: that is about branches.
    remote.git(&["config", "receive.denyNonFastForwards", "true"]);
    let line = pushed_one(push_leased(a, &two, SESSION, &one).ok());
    assert_eq!((line.flag, line.reason.as_str()), ('+', "forced update"));
    assert_eq!(on_remote(), Some(two.clone()));
    assert_eq!(refusal(&push_leased(a, &three, SESSION, &one)), stale);
    assert_eq!(on_remote(), Some(two.clone()));

    // A stale lease is not noticed when the remote has the wanted value already.
    let line = pushed_one(push_leased(a, &two, SESSION, &one).ok());
    assert_eq!((line.flag, line.summary.as_str()), ('=', "[up to date]"));

    // Delete, also where the remote refuses deletions: that is about branches too.
    remote.git(&["config", "receive.denyDeletes", "true"]);
    let run = push_leased(a, "", SESSION, &one);
    assert_eq!(refusal(&run), stale);
    assert_eq!(pushed_one(&run).refs, format!("(delete):{SESSION}"));
    assert_eq!(on_remote(), Some(two.clone()));
    let line = pushed_one(push_leased(a, "", SESSION, &two).ok());
    assert_eq!(
        (line.flag, line.refs, line.summary),
        ('-', format!(":{SESSION}"), "[deleted]".to_string())
    );
    assert_eq!(on_remote(), None);

    // Of a ref that is gone: refused with the old value, a success with a warning without one.
    assert_eq!(refusal(&push_leased(a, "", SESSION, &two)), stale);
    let run = push_leased(a, "", SESSION, "");
    let line = pushed_one(run.ok());
    assert_eq!(
        (line.flag, line.refs, line.summary),
        ('-', format!(":{SESSION}"), "[deleted]".to_string())
    );
    // Git 2.34 starts it with a capital letter, Git 2.56 does not.
    let warning = "warning: deleting a non-existent ref";
    assert!(
        run.err().to_lowercase().contains(warning),
        "{}",
        run.describe()
    );

    // Both settings do stop the same changes of a branch, so they were on.
    let branch = "refs/heads/other";
    let code = a.git(&["rev-parse", "HEAD~1"]);
    push_leased(a, &a.head(), branch, "").ok();
    assert_eq!(
        refusal(&push_leased(a, &code, branch, &a.head())),
        "[remote rejected] (non-fast-forward)"
    );
    assert_eq!(
        refusal(&push_leased(a, "", branch, &a.head())),
        "[remote rejected] (deletion prohibited)"
    );
}

#[test]
fn fact_03_a_session_ref_is_a_compare_and_swap() {
    // REQ-SYNC-005, REQ-SYNC-009
    with_each_git(|git| a_session_ref_is_a_compare_and_swap(git, Format::Sha1));
}

// ----------------------------------------------------------------- 4. the ledger push when the remote is not as expected

#[test]
fn fact_04_a_ledger_push_is_refused_when_the_remote_moved() {
    // REQ-SYNC-005
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, b, remote) = (&field.a, &field.b, &field.remote);
        let first = publish(a, "one", &[]);
        Call::fetch(b).run(&["origin", LEDGER]).ok();
        let moved = publish(b, "two", &[&first]);

        // The same event has two reasons: one when the pusher does not have the remote's commit, one when it does.
        let late = register_commit(a, "late", &[&first]);
        let run = push_ledger(a, &late);
        assert_eq!(refusal(&run), "[rejected] (fetch first)");
        assert!(pushed(&run)[0].done);
        Call::fetch(a).run(&["origin", LEDGER]).ok();
        assert_eq!(
            refusal(&push_ledger(a, &late)),
            "[rejected] (non-fast-forward)"
        );
        assert_eq!(value(remote, LEDGER), Some(moved.clone()));

        // With a lease, the way step 6 of §5.5 has it ("the fetched commit as the expected old value").
        let run = push_leased(a, &late, LEDGER, &first);
        assert_eq!(refusal(&run), "[rejected] (stale info)");
        // And what a lease takes away: with the right old value a commit that drops the history is accepted.
        let line = pushed_one(push_leased(a, &late, LEDGER, &moved).ok());
        assert_eq!((line.flag, line.reason.as_str()), ('+', "forced update"));

        // A hook of the remote refuses. The status is the same, the summary is not.
        let next = register_commit(a, "next", &[&late]);
        let hook = remote.dir.join("hooks/pre-receive");
        script(&hook, "echo 'You may not.' >&2\nexit 1\n");
        let run = push_ledger(a, &next);
        assert_eq!(
            refusal(&run),
            "[remote rejected] (pre-receive hook declined)"
        );
        run.says("remote: You may not.");
        std::fs::remove_file(&hook).expect("a hook");
        let hook = remote.dir.join("hooks/update");
        script(&hook, "exit 1\n");
        assert_eq!(
            refusal(&push_ledger(a, &next)),
            "[remote rejected] (hook declined)"
        );
        std::fs::remove_file(&hook).expect("a hook");

        // A server that hides the refs.
        remote.git(&["config", "transfer.hideRefs", "refs/register"]);
        assert_eq!(
            refusal(&push_ledger(a, &next)),
            "[remote rejected] (deny updating a hidden ref)"
        );
        assert!(Call::look(a).run(&["origin", LEDGER]).ok().out().is_empty());

        // No remote there: another status, and nothing on standard output.
        a.git(&[
            "remote",
            "add",
            "gone",
            &url(&field.sandbox.path("gone.git")),
        ]);
        for name in ["gone", "never-configured"] {
            Call::push(a)
                .run(&[name, &to_ledger(&next)])
                .refused(128)
                .says("does not appear to be a git repository");
            Call::look(a).run(&[name, LEDGER]).refused(128);
            Call::fetch(a).run(&[name, LEDGER]).refused(128);
        }
    });
}

// -------------------------------------------------------------------------------------------- 5. two clones at once

/// What a push that lost against another one says. The first group is decided by the pusher, which saw the new value;
/// the second by the remote, when the value changed after the pusher had looked.
const LOST_BEFORE: [&str; 3] = [
    "[rejected] (fetch first)",
    "[rejected] (non-fast-forward)",
    "[rejected] (stale info)",
];

/// What Git 2.56 can say, rarely, to a push that lost against one that **deletes** the ref. After the deletion the remote's
/// Git removes the directories that became empty, `refs/register/sessions/ab` and then `sessions`. The loser is creating
/// them for its lock file at that moment, and gives up after three tries. Git 2.34 says `(failed to update ref)` then, as
/// always. The words stand for any failure outside the one ref, a directory that cannot be written for example, so they
/// do not show that the ref moved.
const LOST_TO_A_DELETION: &str = "[remote rejected] (failed to update refs)";

fn lost_during(reason: &str, one_deletes: bool) -> bool {
    if one_deletes && reason == LOST_TO_A_DELETION {
        return true;
    }
    [
        "[remote rejected] (incorrect old value provided)",
        "[remote rejected] (reference already exists)",
        "[remote rejected] (reference does not exist)",
        "[remote rejected] (failed to update ref)",
    ]
    .contains(&reason)
}

/// Which of two pushes won, and what the other one said. Exactly one must have won, and the other one must have lost in
/// one of the `known` ways.
#[track_caller]
fn one_winner(runs: [Run; 2], known: impl Fn(&str) -> bool) -> (usize, String) {
    let winners: Vec<usize> = (0..2).filter(|&i| runs[i].status == Some(0)).collect();
    let [winner] = winners[..] else {
        panic!(
            "{} winners\n{}\n{}",
            winners.len(),
            runs[0].describe(),
            runs[1].describe()
        );
    };
    let lost = &runs[1 - winner];
    let reason = refusal(lost);
    assert!(
        known(&reason),
        "another refusal: {reason}\n{}",
        lost.describe()
    );
    (winner, reason)
}

#[test]
fn fact_05_one_of_two_ledger_pushes_wins_and_the_other_merges() {
    // REQ-SYNC-005. Nothing here depends on speed: whether the pushes really overlap decides only which words the loser
    // reads. The next test makes them overlap.
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let clones = [&field.a, &field.b];
        let mut old = publish(clones[0], "start", &[]);
        Call::fetch(clones[1]).run(&["origin", LEDGER]).ok();
        let mut said = BTreeSet::new();
        for round in 0..50 {
            // Side by side, because a busy machine takes a tenth of a second to start a program.
            let commits = std::thread::scope(|scope| {
                [0, 1]
                    .map(|i| {
                        let (repo, old) = (clones[i], &old);
                        scope.spawn(move || {
                            register_commit(repo, &format!("round {round} of {i}"), &[old])
                        })
                    })
                    .map(|made| made.join().expect("a commit"))
            });
            let started = [0, 1].map(|i| start_ledger_push(clones[i], &commits[i]));
            let (winner, reason) = one_winner(started.map(Started::wait), |reason| {
                LOST_BEFORE.contains(&reason) || lost_during(reason, false)
            });
            let loser = 1 - winner;
            assert_eq!(value(&field.remote, LEDGER), Some(commits[winner].clone()));
            said.insert(reason);

            Call::fetch(clones[loser]).run(&["origin", LEDGER]).ok();
            let both = [commits[winner].as_str(), &commits[loser]];
            old = publish(clones[loser], &format!("merge {round}"), &both);
            Call::fetch(clones[winner]).run(&["origin", LEDGER]).ok();
        }
        // Every commit of every round is in the ledger: the start, and three for each round.
        let commits = field.remote.git(&["rev-list", "--count", LEDGER]);
        assert_eq!(commits, "151");
        for repo in clones {
            assert_store_has_all(repo, &old);
        }
        eprintln!("the losers read: {said:?}");
    });
}

#[test]
fn fact_05_a_remote_that_moves_during_the_push_refuses_in_other_words() {
    // REQ-SYNC-005. NOT AS WRITTEN: "stale info" and "fetch first" are not all that "the remote moved" looks like. When
    // the value changes after the pusher looked, the remote refuses, with the summary that a hook's refusal has too.
    //
    // A hook on the remote holds each push until both have arrived, so both have looked at the old value.
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, b, remote) = (&field.a, &field.b, &field.remote);
        let gate = field.sandbox.path("gate");
        script(
            &remote.dir.join("hooks/pre-receive"),
            &format!(
                "cat >/dev/null\n: >'{0}'/$$\ni=0\n\
                 while [ \"$(ls '{0}' | wc -l)\" -lt 2 ] && [ $i -lt 1000 ]; do sleep 0.05; i=$((i+1)); done\n",
                text(&gate)
            ),
        );
        let mut said = BTreeSet::new();
        // Both push to `name` with the same expected value; an empty commit deletes. Returns the new value.
        let mut race = |name: &str, expected: &str, commits: [&str; 2]| {
            drop(std::fs::remove_dir_all(&gate));
            std::fs::create_dir_all(&gate).expect("a directory");
            let lease = format!("--force-with-lease={name}:{expected}");
            let start = |repo, commit: &str| {
                Call::push(repo).start(&[&lease, "origin", &format!("{commit}:{name}")])
            };
            let started = [start(a, commits[0]), start(b, commits[1])];
            let (winner, reason) = one_winner(started.map(Started::wait), |reason| {
                lost_during(reason, commits.contains(&""))
            });
            said.insert(reason);
            let now = value(remote, name).unwrap_or_default();
            assert_eq!(now, commits[winner]);
            now
        };
        for round in 0..10 {
            let name = format!("{SESSION}{round}");
            let mine = register_commit(a, &format!("a {round}"), &[]);
            let theirs = register_commit(b, &format!("b {round}"), &[]);
            let created = race(&name, "", [&mine, &theirs]);
            let mine = register_commit(a, &format!("a {round} again"), &[]);
            let theirs = register_commit(b, &format!("b {round} again"), &[]);
            let replaced = race(&name, &created, [&mine, &theirs]);
            let theirs = register_commit(b, &format!("b {round} a third time"), &[]);
            race(&name, &replaced, ["", &theirs]);
        }
        eprintln!("the losers read: {said:?}");
    });
}

#[test]
fn fact_05_a_creation_refused_because_its_directory_went_goes_through_at_the_second_try() {
    // REQ-SYNC-005. A push can be refused although nobody touched its ref: when a neighbouring session's ref is deleted,
    // the remote's Git removes the directories that became empty, and this push was making them for its lock file.
    //
    // Two pushes meet like that about once in a thousand times. Here the test itself removes the empty directories for as
    // long as the first try runs, and only then. A round in which the push gets through all the same shows nothing and is
    // counted; when too few pushes are refused, the test fails.
    const WANTED: usize = 10;
    const ROUNDS: usize = 300;
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (repo, remote) = (&field.a, &field.remote);
        let directory = remote.dir.join("refs/register/sessions/ab");
        let mut said = BTreeSet::new();
        let (mut refused, mut rounds) = (0, 0);
        while refused < WANTED && rounds < ROUNDS {
            let name = format!("{SESSION}{rounds}");
            let commit = register_commit(repo, &format!("round {rounds}"), &[]);
            rounds += 1;
            let first = std::thread::scope(|scope| {
                let push = scope.spawn(|| push_leased(repo, &commit, &name, ""));
                while !push.is_finished() {
                    // Fails when there is no such directory, or when it holds something.
                    drop(std::fs::remove_dir(&directory));
                    drop(std::fs::remove_dir(directory.parent().expect("a parent")));
                }
                push.join().expect("a push")
            });
            if first.status != Some(0) {
                refused += 1;
                let reason = refusal(&first);
                assert!(
                    [
                        LOST_TO_A_DELETION,
                        "[remote rejected] (failed to update ref)"
                    ]
                    .contains(&reason.as_str()),
                    "another refusal: {}",
                    first.describe()
                );
                said.insert(reason);
                // Nothing moved: the ref still has the value that the push expected, none.
                assert_eq!(value(remote, &name), None);
                let look = Call::look(repo).run(&["origin", &name]);
                look.ok();
                assert_eq!(look.out(), "", "the ref is absent");

                push_leased(repo, &commit, &name, "").ok();
            }
            assert_eq!(value(remote, &name), Some(commit.clone()));
            // The directories must be empty for the next round.
            push_leased(repo, "", &name, &commit).ok();
        }
        assert_eq!(
            refused, WANTED,
            "only {refused} of {rounds} pushes could be made to fail, so the second try was not shown"
        );
        eprintln!(
            "{refused} of {rounds} pushes were refused and went through at the second try: {said:?}"
        );
    });
}

// ----------------------------------------------------------------------------------- 6. the user's own configuration

/// The URLs that `git remote get-url` shows: for fetching, then for pushing.
#[track_caller]
fn urls(repo: &Repo, name: &str) -> (Vec<String>, Vec<String>) {
    let list = |args: &[&str]| repo.git(args).lines().map(str::to_string).collect();
    (
        list(&["remote", "get-url", "--all", name]),
        list(&["remote", "get-url", "--push", "--all", name]),
    )
}

#[test]
fn fact_06_url_rewrites_apply() {
    // REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, first) = (&field.a, url(&field.remote.dir));
        let second = field.second_remote("second.git");
        let root = first.strip_suffix("remote.git").expect("the name");
        a.git(&["remote", "add", "short", "work:remote.git"]);
        a.git(&["config", &format!("url.{root}.insteadOf"), "work:"]);
        assert_eq!(urls(a, "short"), (vec![first.clone()], vec![first.clone()]));
        let one = register_commit(a, "one", &[]);
        let run = Call::push(a).run(&["short", &to_ledger(&one)]);
        assert_eq!(pushed(run.ok())[0].url, first);
        assert_eq!(value(&field.remote, LEDGER), Some(one.clone()));

        let key = format!("url.{}.pushInsteadOf", url(&second.dir));
        a.git(&["config", &key, "work:remote.git"]);
        assert_eq!(
            urls(a, "short"),
            (vec![first.clone()], vec![url(&second.dir)])
        );
        let two = register_commit(a, "two", &[&one]);
        let run = Call::push(a).run(&["short", &to_ledger(&two)]);
        assert_eq!(pushed(run.ok())[0].url, url(&second.dir));
        assert_eq!(value(&second, LEDGER), Some(two));
        // Looking and fetching stay with the first, so what was pushed is not seen.
        Call::look(a).run(&["short", LEDGER]).ok().says(&one);
        Call::fetch(a).run(&["short", LEDGER]).ok();
    });
}

#[test]
fn fact_06_a_push_goes_to_every_push_url() {
    // REQ-SYNC-005, REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, remote) = (&field.a, &field.remote);
        let second = field.second_remote("second.git");
        let both = [url(&remote.dir), url(&second.dir)];
        for address in &both {
            a.git(&["config", "--add", "remote.origin.pushurl", address]);
        }
        assert_eq!(urls(a, "origin"), (vec![both[0].clone()], both.to_vec()));
        let flags = |run: &Run| -> Vec<(String, char)> {
            let all = pushed(run).into_iter();
            all.map(|to| (to.url, to.refs[0].flag)).collect()
        };
        let expect =
            |flags: [char; 2]| -> Vec<(String, char)> { both.iter().cloned().zip(flags).collect() };
        let one = register_commit(a, "one", &[]);
        assert_eq!(flags(push_ledger(a, &one).ok()), expect(['*', '*']));
        assert_eq!(value(&second, LEDGER), Some(one.clone()));

        // One of them refuses: status 1, and the other one has the commit, whichever comes first.
        let refuse = "exit 1\n";
        script(&second.dir.join("hooks/pre-receive"), refuse);
        let two = register_commit(a, "two", &[&one]);
        assert_eq!(flags(push_ledger(a, &two).status(1)), expect([' ', '!']));
        assert_eq!(value(remote, LEDGER), Some(two.clone()));
        assert_eq!(value(&second, LEDGER), Some(one));
        assert_eq!(flags(push_ledger(a, &two).status(1)), expect(['=', '!']));
        std::fs::remove_file(second.dir.join("hooks/pre-receive")).expect("a hook");
        script(&remote.dir.join("hooks/pre-receive"), refuse);
        let three = register_commit(a, "three", &[&two]);
        assert_eq!(flags(push_ledger(a, &three).status(1)), expect(['!', ' ']));
        assert_eq!(value(&second, LEDGER), Some(three.clone()));
        std::fs::remove_file(remote.dir.join("hooks/pre-receive")).expect("a hook");

        // The two now differ. One lease cannot be right for both.
        let four = register_commit(a, "four", &[&three]);
        let run = push_leased(a, &four, LEDGER, &two);
        assert_eq!(flags(run.status(1)), expect([' ', '!']));

        // One of them is not there: status 128, and those after it are not tried.
        let gone = url(&field.sandbox.path("gone.git"));
        let five = register_commit(a, "five", &[&four]);
        a.git(&["config", "--unset-all", "remote.origin.pushurl"]);
        a.git(&["config", "--add", "remote.origin.pushurl", &gone]);
        a.git(&["config", "--add", "remote.origin.pushurl", &both[0]]);
        push_ledger(a, &five).refused(128);
        assert_eq!(value(remote, LEDGER), Some(four));
        a.git(&["config", "--unset-all", "remote.origin.pushurl"]);
        a.git(&["config", "--add", "remote.origin.pushurl", &both[0]]);
        a.git(&["config", "--add", "remote.origin.pushurl", &gone]);
        assert_eq!(flags(push_ledger(a, &five).status(128)).len(), 1);
        assert_eq!(value(remote, LEDGER), Some(five));
    });
}

#[test]
fn fact_06_a_conditional_include_applies() {
    // REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, b) = (&field.a, &field.b);
        let second = field.second_remote("second.git");
        let work = field.sandbox.file(
            "home/work.inc",
            format!(
                "[url \"{}\"]\n\tinsteadOf = {}\n",
                url(&second.dir),
                url(&field.remote.dir)
            ),
        );
        // The condition names the directory of `a`, so `b` is not in it.
        let global = field.sandbox.file(
            "home/global",
            format!(
                "[includeIf \"gitdir:{}/\"]\n\tpath = {work}\n",
                text(&a.dir)
            ),
        );
        for (repo, target) in [(a, &second), (b, &field.remote)] {
            let commit = register_commit(repo, "one", &[]);
            let run = Call::push(repo)
                .variable("GIT_CONFIG_GLOBAL", &global)
                .run(&["origin", &to_ledger(&commit)]);
            assert_eq!(pushed(run.ok())[0].url, url(&target.dir));
            assert_eq!(value(target, LEDGER), Some(commit.clone()));
            let run = Call::look(repo)
                .variable("GIT_CONFIG_GLOBAL", &global)
                .run(&["origin", LEDGER]);
            assert_eq!(run.ok().out(), format!("{commit}\t{LEDGER}\n"));
        }
    });
}

#[test]
fn fact_06_the_configuration_of_a_linked_worktree_applies() {
    // REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let a = &field.a;
        let (first, second) = (url(&field.remote.dir), field.second_remote("second.git"));
        let tree = field.sandbox.worktree(a, "tree");
        a.git(&["config", "extensions.worktreeConfig", "true"]);
        let other = url(&second.dir);
        tree.git(&["config", "--worktree", "remote.origin.pushurl", &other]);
        let only = |address: &String| vec![address.clone()];
        assert_eq!(urls(&tree, "origin"), (only(&first), only(&other)));
        assert_eq!(urls(a, "origin"), (only(&first), only(&first)));
        let one = register_commit(&tree, "one", &[]);
        push_ledger(&tree, &one).ok();
        assert_eq!(value(&second, LEDGER), Some(one.clone()));
        assert_eq!(value(&field.remote, LEDGER), None);
        push_ledger(a, &one).ok();
        assert_eq!(value(&field.remote, LEDGER), Some(one));

        // `remote.<name>.url` is a list: one in the worktree does not replace the shared one, it comes after it. The
        // worktree then fetches from the shared URL and pushes to both.
        tree.git(&["config", "--worktree", "--unset", "remote.origin.pushurl"]);
        tree.git(&["config", "--worktree", "remote.origin.url", &other]);
        let both = vec![first, other];
        assert_eq!(urls(&tree, "origin"), (both.clone(), both));
    });
}

#[test]
fn fact_06_settings_for_pushing_and_fetching_apply_too() {
    // REQ-SYNC-009. NOT AS WRITTEN: ARCHITECTURE §5.5 ends with "no other option taken from configuration", but the push
    // that it describes takes these. Each is a setting that a user can have for a good reason.
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, remote) = (&field.a, &field.remote);
        let commit = register_commit(a, "one", &[]);
        let push = |setting: &str, options: &[&str]| {
            let mut args = options.to_vec();
            let refs = to_ledger(&commit);
            args.extend_from_slice(&["origin", &refs]);
            Call::push(a).config(setting).run(&args)
        };
        // Status 0, `Done`, and nothing was sent.
        let setting = "push.recurseSubmodules=only";
        let run = push(setting, &[]);
        assert_eq!(run.ok().out(), "Done\n");
        assert_eq!(value(remote, LEDGER), None);
        // Status 128 with a remote that does not offer them.
        push("push.gpgSign=true", &[]).refused(128);
        push("push.pushOption=x", &[]).refused(128);
        push("remote.origin.mirror=true", &[]).refused(128);
        assert_eq!(value(remote, LEDGER), None);
        // What takes them away. An empty `push.pushOption` clears the list.
        push(setting, &["--no-recurse-submodules"]).ok();
        assert_eq!(value(remote, LEDGER), Some(commit.clone()));
        push("push.gpgSign=true", &["--no-signed"]).ok();
        Call::push(a)
            .config("push.pushOption=x")
            .config("push.pushOption=")
            .run(&["origin", &to_ledger(&commit)])
            .ok();
        for harmless in [
            "push.followTags=true",
            "push.default=nothing",
            "push.useForceIfIncludes=true",
            "remote.origin.push=refs/heads/main:refs/heads/elsewhere",
        ] {
            let next = register_commit(a, harmless, &[&value(remote, LEDGER).expect("a ledger")]);
            let before = remote
                .refs()
                .replace(&value(remote, LEDGER).expect("a ledger"), &next);
            let run = Call::push(a)
                .config(harmless)
                .run(&["origin", &to_ledger(&next)]);
            pushed_one(run.ok());
            assert_eq!(remote.refs(), before, "with {harmless}");
        }

        // Settings for fetching: none removes a ref or adds a tag in the code repository.
        let b = &field.b;
        remote.git(&["tag", "new-on-the-remote", "main"]);
        b.git(&["tag", "mine"]);
        b.git(&["update-ref", "refs/remotes/origin/gone", "HEAD"]);
        for (name, value) in [
            ("fetch.prune", "true"),
            ("fetch.pruneTags", "true"),
            ("remote.origin.tagOpt", "--tags"),
            ("fetch.recurseSubmodules", "true"),
            ("fetch.writeCommitGraph", "true"),
        ] {
            b.git(&["config", name, value]);
        }
        unchanged(b, || Call::fetch(b).run(&["origin", LEDGER]).ok().status);
        // The last one writes a commit-graph into the store. It covers commits of the code repository, which the store does
        // not have.
        let verify = ["commit-graph", "verify"];
        assert_eq!(b.store().git_run(&verify, b"").status, Some(1));
    });
}

// ---------------------------------------------------------------------------------------------------------- 7. hooks

const LOCAL_HOOKS: [&str; 2] = ["pre-push", "reference-transaction"];

#[test]
fn fact_07_hooks_of_the_code_repository_do_not_run() {
    // REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, remote) = (&field.a, &field.remote);
        let log = field.sandbox.path("local.log");
        logging_hooks(&a.git_dir().join("hooks"), &LOCAL_HOOKS, &log);
        let one = publish(a, "one", &[]);
        Call::fetch(a).run(&["origin", LEDGER]).ok();
        assert_eq!(take_log(&log), "");
        // They do run for the user's own commands.
        a.git(&["push", "-q", "origin", "HEAD:refs/heads/mine"]);
        assert!(take_log(&log).starts_with("pre-push origin "));

        // On the remote everything runs: the setting is not passed on.
        let log = field.sandbox.path("remote.log");
        let names = [
            "pre-receive",
            "update",
            "reference-transaction",
            "post-receive",
            "post-update",
        ];
        logging_hooks(&remote.dir.join("hooks"), &names, &log);
        let two = publish(a, "two", &[&one]);
        let written = take_log(&log);
        for name in names {
            assert!(written.contains(name), "no {name} in\n{written}");
        }
        assert!(written.contains(&format!("pre-receive \n{one} {two} {LEDGER}\n")));
        Call::fetch(a).run(&["origin", LEDGER]).ok();
        assert_eq!(take_log(&log), "", "a fetch runs nothing there");
    });
}

#[test]
fn fact_07_hooks_of_the_configuration_run_all_the_same() {
    // REQ-SYNC-008, REQ-SYNC-009. NOT AS WRITTEN: an empty `core.hooksPath` does not turn off hooks that are in the
    // configuration (`hook.<name>.command`, Git 2.54 and later), and those are what `init` writes (ARCHITECTURE §5.9).
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let a = &field.a;
        let log = field.sandbox.path("local.log");
        let command = field.sandbox.path("home/hook");
        script(
            &command,
            &format!("echo ran >> '{}'\ncat >/dev/null\n", text(&log)),
        );
        a.git(&["config", "hook.gitregister-x.command", text(&command)]);
        for event in LOCAL_HOOKS {
            a.git(&["config", "--add", "hook.gitregister-x.event", event]);
        }
        // An older Git does not know such hooks and ignores the settings.
        let known = a.git_run(&["hook", "list", "pre-push"]).status == Some(0);
        let one = publish(a, "one", &[]);
        assert_eq!(!take_log(&log).is_empty(), known, "the push");
        Call::fetch(a).run(&["origin", LEDGER]).ok();
        assert_eq!(!take_log(&log).is_empty(), known, "the fetch");

        // Each event has a switch of its own.
        let off = |call: Call<'_>, args: &[&str]| {
            let call = NO_CONFIG_HOOKS.iter().fold(call, |c, s| c.config(s));
            call.run(args).ok();
        };
        let two = register_commit(a, "two", &[&one]);
        off(Call::push(a), &["origin", &to_ledger(&two)]);
        off(Call::fetch(a), &["origin", LEDGER]);
        assert_eq!(take_log(&log), "");
        assert_eq!(value(&field.remote, LEDGER), Some(two));
    });
}

#[test]
fn fact_07_a_hook_of_the_configuration_is_turned_off_by_its_name() {
    // REQ-SYNC-008, REQ-SYNC-009. Two ways, for one command. A Git without such hooks ignores the settings.
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let a = &field.a;
        let log = field.sandbox.path("local.log");
        let command = field.sandbox.path("home/hook");
        for name in ["linter", "other"] {
            a.git(&[
                "config",
                &format!("hook.{name}.command"),
                &format!("{} {name}", text(&command)),
            ]);
            a.git(&["config", &format!("hook.{name}.event"), "pre-push"]);
        }
        script(
            &command,
            &format!("echo \"$1\" >> '{}'\ncat >/dev/null\n", text(&log)),
        );
        let known = a.git_run(&["hook", "list", "pre-push"]).status == Some(0);
        let expect = |names: &str| if known { names } else { "" }.to_string();
        let mut last = publish(a, "none", &[]);
        assert_eq!(take_log(&log), expect("linter\nother\n"));
        for setting in ["hook.linter.enabled=false", "hook.linter.event="] {
            let next = register_commit(a, setting, &[&last]);
            let run = unchanged(a, || {
                Call::push(a)
                    .config(setting)
                    .run(&["origin", &to_ledger(&next)])
            });
            run.ok();
            assert!(run.err().is_empty(), "{}", run.describe());
            assert_eq!(take_log(&log), expect("other\n"), "with {setting}");
            assert_eq!(value(&field.remote, LEDGER), Some(next.clone()));
            // The fetch takes them too.
            let run = Call::fetch(a).config(setting).run(&["origin", LEDGER]);
            assert!(run.ok().all().is_empty(), "{}", run.describe());
            last = next;
        }
    });
}

// ----------------------------------------------------------------------------------------------- 8. a linked worktree

#[test]
fn fact_08_a_linked_worktree_uses_the_same_store() {
    // REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, b) = (&field.a, &field.b);
        let tree = field.sandbox.worktree(b, "tree");
        assert_ne!(tree.git_dir(), b.git_dir());
        assert_eq!(tree.store().path, b.store().path);
        let one = publish(a, "one", &[]);
        unchanged(&tree, || {
            Call::fetch(&tree).run(&["origin", LEDGER]).ok();
        });
        assert_store_has_all(b, &one);
        for repo in [&tree, b] {
            assert!(!repo.git_dir().join("FETCH_HEAD").exists());
        }
        let two = register_commit(&tree, "two", &[&one]);
        unchanged(&tree, || push_ledger(&tree, &two).ok().status);
        assert_eq!(value(&field.remote, LEDGER), Some(two.clone()));
        push_leased(&tree, &one, SESSION, "").ok();
        let run = push_leased(&tree, &two, SESSION, "");
        assert_eq!(refusal(&run), "[rejected] (stale info)");
        push_leased(&tree, "", SESSION, &one).ok();
    });
}

// --------------------------------------------------------------------------------------------- 9. incomplete clones

/// Makes `repo` note each time that it starts the other end of a fetch, and returns the file.
fn count_fetches(field: &Field, repo: &Repo) -> std::path::PathBuf {
    let log = field.sandbox.path("fetches.log");
    let program = field.sandbox.path("home/upload-pack");
    script(
        &program,
        &format!(
            "echo fetch >> '{}'\nexec git-upload-pack \"$@\"\n",
            text(&log)
        ),
    );
    repo.git(&["config", "remote.origin.uploadpack", text(&program)]);
    log
}

#[test]
fn fact_09_in_a_partial_clone_the_filter_applies_to_the_register() {
    // REQ-NFR-009, REQ-SYNC-009. NOT AS WRITTEN: the fetch of §5.5 uses the filter of the partial clone, so the store gets
    // the ledger without its records. The next push then fetches them, into the code repository.
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let one = publish(&field.a, "one", &[]);
        let note = field.a.store().git(&["rev-parse", &format!("{one}:note")]);
        let part = field.clone_with("part", &["--filter=blob:none", "--no-checkout"]);
        let log = count_fetches(&field, &part);
        unchanged(&part, || {
            Call::fetch(&part).run(&["origin", LEDGER]).ok();
        });
        assert_eq!(take_log(&log), "fetch\n");
        assert!(store_has(&part, &one));
        assert!(!store_has(&part, &note), "the store has the record");
        // A store that is told of a promisor asks for what it lacks, from a remote that only the code repository knows. So
        // `extensions.partialClone` has to stay unset there. The transport commands never read the store's configuration.
        let read = ["cat-file", "blob", &note];
        let remote = "does not appear to be a git repository";
        part.store().git_run(&read, b"").refused(128).hides(remote);
        for (name, value) in [
            ("core.repositoryFormatVersion", "1"),
            ("extensions.partialClone", "origin"),
        ] {
            part.store().git(&["config", name, value]);
        }
        part.store().git_run(&read, b"").refused(128).says(remote);
        assert_eq!(take_log(&log), "");

        let two = register_commit(&part, "two", &[&one]);
        push_ledger(&part, &two).ok();
        assert_eq!(take_log(&log), "fetch\n", "the push fetched");
        assert!(code_has(&part, &note), "and wrote to the code repository");
    });
}

#[test]
fn fact_09_with_no_filter_a_partial_clone_works() {
    // REQ-NFR-009, REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let one = publish(&field.a, "one", &[]);
        let part = field.clone_with("part", &["--filter=blob:none", "--no-checkout"]);
        let missing = part.git(&["rev-list", "--objects", "--missing=print", "HEAD"]);
        assert!(missing.lines().any(|line| line.starts_with('?')));
        let log = count_fetches(&field, &part);
        unchanged(&part, || {
            Call::fetch(&part)
                .run(&["--no-filter", "origin", LEDGER])
                .ok();
            assert_eq!(take_log(&log), "fetch\n", "one connection, no lazy fetch");
            assert_store_has_all(&part, &one);
            let two = register_commit(&part, "two", &[&one]);
            push_ledger(&part, &two).ok();
            push_leased(&part, &two, SESSION, "").ok();
        });
        assert_eq!(take_log(&log), "", "a push that fetches");
        // The store works with no `extensions.partialClone`, and the fetch does not set it.
        let set = ["config", "--get-regexp", "^(extensions|remote)[.]"];
        assert_eq!(part.store().git_run(&set, b"").status, Some(1));
        part.store().git(&["fsck", "--strict"]);
    });
}

#[test]
fn fact_09_a_shallow_clone_works() {
    // REQ-NFR-009, REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let one = publish(&field.a, "one", &[]);
        let two = publish(&field.a, "two", &[&one]);
        let shallow = field.clone_with("shallow", &["--depth=1"]);
        let list = std::fs::read_to_string(shallow.git_dir().join("shallow")).expect("a list");
        assert_eq!(list.trim_end(), shallow.head());
        let log = count_fetches(&field, &shallow);
        unchanged(&shallow, || {
            Call::fetch(&shallow).run(&["origin", LEDGER]).ok();
            assert_eq!(take_log(&log), "fetch\n");
            // The whole history of the ledger, although the clone has one commit of the code.
            assert_store_has_all(&shallow, &two);
            assert!(store_has(&shallow, &one));
            let three = register_commit(&shallow, "three", &[&two]);
            push_ledger(&shallow, &three).ok();
            push_leased(&shallow, &three, SESSION, "").ok();
            assert_eq!(value(&field.remote, LEDGER), Some(three));
        });
        assert_eq!(take_log(&log), "");
        assert!(!shallow.store().path.join("shallow").exists());
        field.remote.git(&["fsck", "--connectivity-only"]);
    });
}

// ------------------------------------------------------------------------------------------------------ 10. ls-remote

#[test]
fn fact_10_one_look_shows_the_ledger_the_branches_and_the_tags() {
    // REQ-SYNC-009
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, remote) = (&field.a, &field.remote);
        let patterns = ["origin", LEDGER, "refs/heads/*", "refs/tags/*"];
        let look = |options: &[&str]| Call::look(a).run(&[options, &patterns].concat());
        let ledger = publish(a, "one", &[]);
        remote.git(&["branch", "deep/er/branch", "main"]);
        let main = value(remote, "main").expect("a branch");
        let tag = value(remote, "refs/tags/v1").expect("a tag");
        let code = [
            format!("{main}\trefs/heads/deep/er/branch\n"),
            format!("{main}\trefs/heads/main\n"),
        ]
        .concat();
        let tags = [
            format!("{main}\trefs/tags/light\n"),
            format!("{tag}\trefs/tags/v1\n"),
            format!("{main}\trefs/tags/v1^{{}}\n"),
        ]
        .concat();
        let run = look(&["--exit-code"]);
        assert_eq!(run.ok().out(), format!("{code}{ledger}\t{LEDGER}\n{tags}"));

        // NOT AS ONE MIGHT READ IT: without a ledger the status is still 0, because the branches match. Only when
        // nothing matches at all is it 2.
        remote.git(&["update-ref", "-d", LEDGER]);
        let run = look(&["--exit-code"]);
        assert_eq!(run.ok().out(), format!("{code}{tags}"));
        let run = Call::look(a).run(&["--exit-code", "origin", LEDGER]);
        assert_eq!(run.status(2).all(), "");
        let run = Call::look(a).run(&["origin", LEDGER]);
        assert_eq!(run.ok().all(), "");

        // A pattern matches the end of a name, so a branch can look like the ledger. Only the whole name tells.
        remote.git(&["branch", LEDGER, "main"]);
        let run = Call::look(a).run(&["--exit-code", "origin", LEDGER]);
        assert_eq!(run.ok().out(), format!("{main}\trefs/heads/{LEDGER}\n"));
    });
}

// ------------------------------------------------------------------------------------------------------- 11. mirrors

#[test]
fn fact_11_a_mirror_push_deletes_the_register_and_pre_push_is_not_told() {
    // REQ-SYNC-006. NOT AS WRITTEN: ARCHITECTURE §5.5 says "`pre-push` sees the deletions in its input". It does not.
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let (a, remote) = (&field.a, &field.remote);
        let ledger = publish(a, "one", &[]);
        push_leased(a, &ledger, SESSION, "").ok();
        // Only what the remote has too, so that the register is all that a mirror push would change.
        a.git(&["remote", "set-head", "origin", "--delete"]);
        a.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
        let log = field.sandbox.path("local.log");
        logging_hooks(&a.git_dir().join("hooks"), &["pre-push"], &log);
        let deleted = |run: &Run| -> Vec<(String, String)> {
            let all = pushed(run.ok()).remove(0).refs.into_iter();
            all.filter(|line| line.flag != '=')
                .map(|line| (line.refs, line.summary))
                .collect()
        };
        let both = [LEDGER, SESSION].map(|name| (format!(":{name}"), "[deleted]".to_string()));
        let started = format!("pre-push origin {}\n", url(&remote.dir));

        // The hook runs, also for a dry run, and its standard input is empty.
        let mirror = ["push", "--mirror", "--porcelain", "origin"];
        let run = a.git_run(&[&mirror[..], &["--dry-run"]].concat());
        assert_eq!(deleted(&run), both);
        assert_eq!(take_log(&log), started);
        assert_eq!(value(remote, LEDGER), Some(ledger.clone()), "a dry run");

        // Deletions that are written out, or come from `--prune`, are in it.
        let told = format!("(delete) {} {LEDGER} {ledger}\n", field.zero());
        a.git(&["push", "-q", "--dry-run", "origin", &format!(":{LEDGER}")]);
        assert_eq!(take_log(&log), format!("{started}{told}"));
        a.git(&[
            "push",
            "-q",
            "--dry-run",
            "--prune",
            "origin",
            "refs/*:refs/*",
        ]);
        assert!(take_log(&log).contains(&told));

        // The real one: the register is gone, and the hook had no word of it.
        assert_eq!(deleted(&a.git_run(&mirror)), both);
        assert_eq!(take_log(&log), started);
        assert_eq!(value(remote, LEDGER), None);
        assert_eq!(value(remote, SESSION), None);
        // The store still has it, so it can be published again.
        push_ledger(a, &ledger).ok();
    });
}

// ------------------------------------------------------------------------------------------------------- 12. SHA-256

#[test]
fn fact_12_facts_1_to_3_hold_with_sha256() {
    // REQ-SYNC-005, REQ-SYNC-009
    with_each_git(|git| {
        a_fetch_writes_only_to_the_store(git, Format::Sha256);
        a_push_sends_a_commit_that_only_the_store_has(git, Format::Sha256);
        a_session_ref_is_a_compare_and_swap(git, Format::Sha256);
    });
}

// -------------------------------------------------------------------------------------------------------- 13. old Git

#[test]
fn fact_13_the_named_git_is_the_one_that_runs() {
    // REQ-SYNC-009. If the switch had no effect, a run with an old Git would show nothing.
    with_each_git(|git| {
        let field = Field::new(git, Format::Sha1);
        let program = git.unwrap_or(Path::new("git"));
        let direct = std::process::Command::new(program)
            .envs([e2e::ceiling()])
            .arg("--version")
            .output()
            .expect("the program runs");
        let version = field.a.git(&["--version"]);
        assert_eq!(version, String::from_utf8_lossy(&direct.stdout).trim_end());
        // The other end of a transport is that Git too.
        let hook = field.remote.dir.join("hooks/pre-receive");
        script(&hook, "git --version >&2\n");
        let one = register_commit(&field.a, "one", &[]);
        push_ledger(&field.a, &one)
            .ok()
            .says(&format!("remote: {version}"));
        eprintln!("{version}");
    });
}
