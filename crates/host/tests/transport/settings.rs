//! Settings of the user that would change what a transport command does: acceptance (e). What is about branches, tags and
//! submodules is not for these refs; where the remote is, and how to reach it, is the user's to say.

use register_core::sync::transport::{Ask, Change, RemoteRef};
use register_host::transport::End;

use crate::support::git;
use crate::{Field, LEDGER, assert_same, each_git, session};

// REQ-SYNC-009, REQ-SYNC-006, REQ-STORE-004
#[test]
fn settings_about_branches_and_objects_change_nothing() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let bundle = field.at("some.bundle");
        git(&field.remote, &["bundle", "create", "-q", &bundle, "main"]);
        for (key, value) in [
            ("push.pushOption", "ci.skip"),
            ("push.default", "matching"),
            ("push.followTags", "true"),
            ("push.negotiate", "true"),
            ("submodule.recurse", "true"),
            ("fetch.recurseSubmodules", "true"),
            ("fetch.writeCommitGraph", "true"),
            ("fetch.unpackLimit", "10000"),
            ("fetch.negotiationAlgorithm", "skipping"),
            ("fetch.fsckObjects", "true"),
            ("fetch.prune", "true"),
            ("fetch.pruneTags", "true"),
            ("fetch.all", "true"),
            // Git writes refs of its own for a bundle, into the repository that it runs in.
            ("fetch.bundleURI", &bundle),
            ("remote.origin.tagOpt", "--tags"),
            ("remote.origin.prune", "true"),
            ("remote.origin.partialCloneFilter", "blob:none"),
            ("transfer.fsckObjects", "true"),
            ("transfer.unpackLimit", "10000"),
            ("transfer.bundleURI", "true"),
            ("core.alternateRefsCommand", "false"),
            ("core.commitGraph", "true"),
            ("gc.auto", "1"),
            ("maintenance.auto", "true"),
            ("gc.autoDetach", "false"),
        ] {
            field.configure(key, value);
        }
        let mut a = field.clone("a");
        let first = a.commit(&[("one", "1\n"), ("two", crate::PROJECT)], &[]);
        a.publish(&first, None);
        git(&field.remote, &["tag", "new", "main"]);
        let mut b = field.clone_with("b", &["--no-tags"]);
        let before = b.footprint();
        assert_eq!(b.fetch_ledger(None), first);
        let second = b.commit(&[("two", "2\n")], &[&first]);
        b.publish(&second, Some(&first));
        assert_eq!(
            b.push_one(Change::write(session('7'), second.clone(), None)),
            End::Taken
        );
        assert_same(&before, &b.footprint());
        assert_eq!(field.value(LEDGER), second.as_str());

        let before = a.footprint();
        assert_eq!(a.fetch_ledger(Some(&first)), second);
        assert_same(&before, &a.footprint());
    });
}

// REQ-SYNC-005, REQ-SYNC-009: with this setting Git pushes nothing, and ends with 0. `submodule.recurse` would undo it.
#[test]
fn a_user_who_pushes_submodules_only_shares_all_the_same() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        field.configure("push.recurseSubmodules", "only");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        a.publish(&one, None);
        assert_eq!(field.value(LEDGER), one.as_str());
    });
}

// REQ-SYNC-006, REQ-NFR-009: Git runs this command through a shell to learn what an alternate has.
#[test]
fn the_command_that_lists_refs_of_alternates_does_not_run() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let first = a.commit(&[("one", "1\n")], &[]);
        a.publish(&first, None);
        let mark = field.at("mark");
        // The first has nothing yet; the second has a ledger that somebody fetched by hand and cut off, so that everything
        // is fetched once more.
        let clones = ["b", "c"].map(|name| field.clone_with(name, &["--filter=blob:none"]));
        let by_hand = format!("{LEDGER}:refs/kept/ledger");
        git(
            &clones[1].code,
            &["fetch", "-q", "--depth=1", "origin", &by_hand],
        );
        for b in &clones {
            let command = format!("touch '{mark}'; true");
            git(&b.code, &["config", "core.alternateRefsCommand", &command]);
        }
        let second = a.commit(&[("two", "2\n")], &[&first]);
        for mut b in clones {
            assert_eq!(b.fetch_ledger(None), first);
            a.publish(&second, Some(&first));
            assert_eq!(b.fetch_ledger(Some(&first)), second);
            let next = b.commit(&[("next", "1\n")], &[&second]);
            b.publish(&next, Some(&second));
            assert!(!std::fs::exists(&mark).unwrap(), "{}", b.code);
            git(&field.remote, &["update-ref", LEDGER, first.as_str()]);
        }
    });
}

// REQ-SYNC-006: Git would send a tag of the user along with the commit that it is about.
#[test]
fn a_tag_on_the_ledger_is_not_pushed() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        field.configure("push.followTags", "true");
        let mut a = field.clone("a");
        let first = a.commit(&[("one", "1\n")], &[]);
        a.publish(&first, None);
        let by_hand = format!("{LEDGER}:refs/kept/ledger");
        git(&a.code, &["fetch", "-q", "origin", &by_hand]);
        for repository in [a.code.clone(), a.layout.store()] {
            let tag = ["tag", "-a", "-m", "x", "mine", first.as_str()];
            git(&repository, &tag);
        }
        let before = git(&field.remote, &["for-each-ref", "refs/tags"]);
        let second = a.commit(&[("two", "2\n")], &[&first]);
        a.publish(&second, Some(&first));
        assert_eq!(git(&field.remote, &["for-each-ref", "refs/tags"]), before);
    });
}

// REQ-STORE-004, REQ-SYNC-006: `git clone` writes `refs/remotes/origin/HEAD`, and a later Git does it in a fetch when it is
// not there. That is for fetches of branches alone.
#[test]
fn nothing_is_written_for_a_remote_that_was_only_added() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let first = a.commit(&[("one", "1\n")], &[]);
        a.publish(&first, None);
        let mut last = first;
        for version in ["0", "2"] {
            for follow in ["", "create", "always"] {
                let code = field.at(&format!("added-{version}{follow}"));
                crate::support::make_repository(&code, "sha1");
                git(&code, &["remote", "add", "origin", &field.url()]);
                git(&code, &["config", "protocol.version", version]);
                if !follow.is_empty() {
                    for key in ["fetch.followRemoteHEAD", "remote.origin.followRemoteHEAD"] {
                        git(&code, &["config", key, follow]);
                    }
                }
                let mut b = field.open(&code);
                let before = b.footprint();
                assert_eq!(b.look(&[Ask::Heads]).unwrap().heads().len(), 3);
                assert_eq!(b.fetch_ledger(None), last);
                let next = b.commit(&[("next", &code)], &[&last]);
                b.publish(&next, Some(&last));
                assert_same(&before, &b.footprint());
                assert_eq!(git(&code, &["for-each-ref", "refs/remotes"]), "");
                last = next;
            }
        }
    });
}

// REQ-SYNC-006: `gc` in the store with the code repository as its alternate would drop what both have.
#[test]
fn many_fetches_start_no_maintenance() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        for (key, value) in [
            ("gc.auto", "1"),
            ("gc.autoPackLimit", "2"),
            ("maintenance.auto", "true"),
            ("gc.autoDetach", "false"),
            ("maintenance.autoDetach", "false"),
        ] {
            field.configure(key, value);
        }
        let (mut a, mut b) = (field.clone("a"), field.clone("b"));
        let mut last = a.commit(&[("one", crate::PROJECT)], &[]);
        a.publish(&last, None);
        b.fetch_ledger(None);
        for round in 1..=6 {
            let next = a.commit(
                &[("one", crate::PROJECT), ("two", &format!("{round}\n"))],
                &[&last],
            );
            a.publish(&next, Some(&last));
            assert_eq!(b.fetch_ledger(Some(&last)), next);
            last = next;
        }
        assert_eq!(b.packs().len(), 7);
    });
}

// REQ-SYNC-009: where the remote is, is the user's to say, for one worktree too.
#[test]
fn the_urls_of_the_user_count() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let place = field.url().replace("remote.git", "");
        field.configure(&format!("url.{place}.insteadOf"), "work:");
        git(&a.code, &["config", "remote.origin.url", "work:remote.git"]);
        let one = a.commit(&[("one", "1\n")], &[]);
        let pushed = a
            .push(&[Change::write(RemoteRef::ledger(), one.clone(), None)])
            .unwrap();
        assert_eq!(
            (pushed.ends[0].1, &pushed.at[0].url),
            (End::Taken, &field.url())
        );
        let mut b = field.clone("b");
        git(&b.code, &["config", "remote.origin.url", "work:remote.git"]);
        assert_eq!(b.fetch_ledger(None), one);

        // A linked worktree with a remote of its own.
        let (other, linked) = (field.at("other.git"), field.at("linked"));
        git("/", &["clone", "-q", "--bare", &field.remote, &other]);
        git(&b.code, &["worktree", "add", "-q", "--detach", &linked]);
        git(&b.code, &["config", "extensions.worktreeConfig", "true"]);
        git(
            &linked,
            &["config", "--worktree", "remote.origin.pushurl", &other],
        );
        let mut linked = field.open(&linked);
        let two = linked.commit(&[("two", "2\n")], &[&one]);
        git(&other, &["update-ref", LEDGER, one.as_str()]);
        linked.publish(&two, Some(&one));
        assert_eq!(field.value(LEDGER), one.as_str());
        assert_eq!(crate::value(&other, LEDGER), two.as_str());
    });
}

// REQ-SYNC-005: a push that the remote cannot take as it is asked for is not taken, whatever the reason.
#[test]
fn a_push_that_git_does_not_start_is_no_success() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        // Signing stays as the user has it, and this remote cannot take it.
        field.configure("push.gpgSign", "true");
        let one = a.commit(&[("one", "1\n")], &[]);
        let pushed = a
            .push(&[Change::write(RemoteRef::ledger(), one, None)])
            .unwrap();
        assert_eq!(pushed.ends[0].1, End::Refused);
        assert!(pushed.no_answer.is_some() && !crate::passed(&pushed.words).is_empty());
        assert_eq!(field.value(LEDGER), "");
    });
}
