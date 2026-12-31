//! What a purge does at a remote, and what is left when it cannot.

use register_kernel::names::LEDGER_REF;

use super::*;

// REQ-PRIV-002, REQ-SYNC-005: the whole way. The session goes from the clone where it is purged, from the remote, and from
// the other clone when that syncs, which never sends it again.
#[test]
fn a_purge_takes_the_session_away_everywhere() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        assert!(two.a.holds(MARKER) && two.b.holds(MARKER) && two.has_marker());
        // The clone has the transcript of the other one too, from the ref of the remote.
        assert!(two.b.holds(&format!("{MARKER} of a")));

        let done = two.purge(&two.a, 0);
        assert_eq!(results(&done), ended("origin", "done"));
        assert!(!two.a.holds(MARKER));
        two.a.shows_purged();
        assert_eq!(two.session_on_remote(SESSION), None);
        assert!(two.session_on_remote("codex:7").is_some());
        assert_eq!((two.tombstones().len(), two.has_marker()), (1, false));
        assert_eq!((two.a.waits(SESSION), two.a.error()), (vec![], None));
        assert_eq!(two.a.names("state/purging"), [""; 0]);

        let there = two.refs();
        two.sync(&two.b, &[], 0);
        assert!(!two.b.holds(MARKER) && two.b.holds("Done."));
        two.b.shows_purged();
        for one in [&two.b, &two.a] {
            two.sync(one, &[], 0);
        }
        assert_eq!(two.refs(), there);
    }
}

// REQ-PRIV-002: a clone that saw the ledger before the tombstone and sends the transcript after the deletion brings it back
// for a moment. The next sync of either takes it away.
#[test]
fn a_transcript_that_was_sent_meanwhile_goes_with_the_next_sync() {
    for is_purger in [true, false] {
        let two = Two::sharing("ledger", gits()[0].clone());
        two.b.did(SESSION, MARKER, 1, "HEAD");
        two.sync(&two.b, &[], 0);
        two.sync(&two.a, &[], 0);
        two.b.ok(&["share", "origin", "all"]);
        let a = two.a.code.clone();
        let mut machine = two.machine(&two.b);
        // The consent is read once at the start, and once before the only push, that of the transcript.
        let mut reads = 0;
        machine.after_read = Some(Box::new(move |path| {
            reads += usize::from(path.ends_with("/consent"));
            if path.ends_with("/consent") && reads == 2 {
                purge_on(&mut Disturbed::new(&a), SESSION, 0);
            }
        }));
        two.sync_on(&mut machine, &[], 0);
        assert_eq!(two.tombstones().len(), 1);
        assert!(two.has_marker(), "the test did not come in between");
        let one = if is_purger { &two.a } else { &two.b };
        two.sync(one, &[], 0);
        assert!(!two.has_marker() && !one.holds(MARKER));
        assert_eq!(two.session_on_remote(SESSION), None);
    }
}

// REQ-PRIV-002, REQ-SYNC-005: a remote that refuses is noted with what happened, and the content is gone here. The next purge
// finishes it, and so does the next sync, which says so.
#[test]
fn a_remote_that_refuses_is_finished_later() {
    for git_program in gits() {
        for finishes_with_sync in [false, true] {
            let two = Two::with_session("all", git_program.clone());
            if finishes_with_sync {
                // The sync has nothing else to do there then, and nothing else that is refused.
                two.a.ok(&["share", "origin", "none"]);
            }
            let there = two.refs();
            two.hook("pre-receive", "echo 'not for you' >&2\nexit 1");
            let done = two.purge(&two.a, 2);
            assert_eq!(results(&done), ended("origin", "refused"));
            assert_eq!((two.refs(), two.a.error()), (there, Some("refused")));
            assert_eq!(two.a.waits(SESSION), waiting("origin", "refused"));
            assert!(!two.a.holds(MARKER));
            let row = "1 session not deleted on every remote yet: 'gitregister sync' tries again";
            assert!(two.a.ok(&["status"]).contains(row));
            // Not done is not done, whoever tries.
            let ran = two.run(&two.a, &["sync"]);
            assert_eq!(ran.status, 2);
            assert!(
                ran.out.contains("  deletion of codex:1: refused\n"),
                "{}",
                ran.out
            );
            assert_eq!(two.a.error(), Some("refused"));
            assert_eq!(two.a.waits(SESSION), waiting("origin", "refused"));

            fs::remove_file(format!("{}/hooks/pre-receive", two.remote)).unwrap();
            if finishes_with_sync {
                let ran = two.run(&two.a, &["sync"]);
                assert_eq!((ran.status, ran.err.as_str()), (0, ""));
                assert!(
                    ran.out.contains("  deletion of codex:1: done\n"),
                    "{}",
                    ran.out
                );
            } else {
                assert_eq!(results(&two.purge(&two.a, 0)), ended("origin", "done"));
                // D103: a purge has no last look at pushes. Only a sync may lift the refusal.
                assert_eq!(
                    (two.session_on_remote(SESSION), two.a.error()),
                    (None, Some("refused"))
                );
                assert!(two.a.names("state/purging").is_empty());
                two.a.ok(&["sync", "origin"]);
            }
            assert_eq!(
                (two.session_on_remote(SESSION), two.a.error()),
                (None, None)
            );
            assert_eq!(two.a.names("state/purging"), [""; 0]);
            assert!(!two.a.ok(&["status"]).contains("not deleted"));
        }
    }
}

// REQ-PRIV-002: a remote that takes the tombstone and refuses the deletion keeps waiting too.
#[test]
fn a_refused_deletion_of_the_ref_waits() {
    let two = Two::with_session("all", gits()[0].clone());
    let script = "case \"$1\" in refs/register/sessions/*) exit 1;; esac";
    two.hook("update", script);
    let done = two.purge(&two.a, 2);
    assert_eq!(results(&done), ended("origin", "refused"));
    let error = text(&list(&done, "remotes")[0], "error");
    assert!(
        error.contains("the deletion of the transcripts of codex:1"),
        "{error}"
    );
    assert_eq!((two.tombstones().len(), two.has_marker()), (1, true));
    assert_eq!(two.a.waits(SESSION), waiting("origin", "refused"));
    fs::remove_file(format!("{}/hooks/update", two.remote)).unwrap();
    assert_eq!(results(&two.purge(&two.a, 0)), ended("origin", "done"));
    assert!(!two.has_marker());
}

// REQ-PRIV-002, REQ-SYNC-007: a remote that is away for a moment is tried again by the next sync, also when nothing is shared
// with it any more. A sync that names no remote goes there for this alone.
#[test]
fn a_remote_that_is_away_is_finished_later() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        two.a.ok(&["share", "origin", "none"]);
        let away = two.a.dir.at("away.git");
        fs::rename(&two.remote, &away).unwrap();
        let done = two.purge(&two.a, 2);
        assert_eq!(results(&done), ended("origin", "unreachable"));
        assert_eq!(two.a.waits(SESSION), waiting("origin", "unreachable"));
        assert_eq!(two.run(&two.a, &["sync"]).status, 2);
        fs::rename(&away, &two.remote).unwrap();
        // A dry run leaves it, and says so.
        let ran = two.run(&two.a, &["sync", "--dry-run"]);
        assert!(
            ran.out.contains("deletion of codex:1: waits"),
            "{}",
            ran.out
        );
        assert!(two.has_marker());
        // A fetch sends nothing.
        two.a.run(&["fetch", "origin"]);
        assert_eq!(two.a.waits(SESSION), waiting("origin", "unreachable"));
        // Nothing but the deletion makes a sync go there.
        git(&two.a.code, &["config", "register.origin.fetch", "false"]);
        let ran = two.run(&two.a, &["sync"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert!(
            ran.out.contains("  deletion of codex:1: done\n"),
            "{}",
            ran.out
        );
        assert_eq!((two.a.waits(SESSION), two.has_marker()), (vec![], false));
    }
}

// REQ-PRIV-002: a remote that nothing is shared with any more loses the session all the same. What else is new here stays.
#[test]
fn no_consent_is_needed() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        two.a.ok(&["share", "origin", "none"]);
        two.a.did("codex:8", "not to be sent", 1, "HEAD");
        assert_eq!(results(&two.purge(&two.a, 0)), ended("origin", "done"));
        assert!(!two.has_marker());
        assert_eq!(
            (two.tombstones().len(), two.session_on_remote("codex:8")),
            (1, None)
        );
    }
}

// REQ-PRIV-002, REQ-SYNC-004: the commit that is published adds the tombstone and no other record, although others wait and
// may go.
#[test]
fn only_the_tombstone_is_published() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        two.a.did("codex:8", "waits", 1, "HEAD");
        let before = two.records_on_remote();
        assert_eq!(results(&two.purge(&two.a, 0)), ended("origin", "done"));
        let mut added = two.records_on_remote();
        added.retain(|path| !before.contains(path));
        assert_eq!(added, two.tombstones());
        assert_eq!(
            (added.len(), two.records_on_remote().len()),
            (1, before.len() + 1)
        );
        assert_eq!(two.session_on_remote("codex:8"), None);
        // They go with the next sync.
        two.sync(&two.a, &[], 0);
        assert!(two.session_on_remote("codex:8").is_some());
    }
}

// REQ-PRIV-002, REQ-SYNC-004: where nothing may be pushed nothing is deleted either, and the remote is kept.
#[test]
fn a_remote_that_is_not_fit_is_kept() {
    let two = Two::with_session("all", gits()[0].clone());
    let there = two.refs();
    for (name, value) in [("mirror", "true"), ("url", "ext::sh -c false")] {
        let setting = format!("remote.origin.{name}");
        git(&two.a.code, &["config", &setting, value]);
        let done = two.purge(&two.a, 2);
        assert_eq!(results(&done), ended("origin", "unfit"), "{name}");
        assert_eq!(two.a.waits(SESSION), waiting("origin", "unfit"));
        assert_eq!(two.refs(), there);
        let out = two.run(&two.a, &["purge", SESSION, "--dry-run"]).out;
        assert!(out.contains("origin: would not be done"), "{out}");
        if name == "mirror" {
            git(&two.a.code, &["config", "--unset", &setting]);
        }
    }
    git(&two.a.code, &["config", "remote.origin.url", &two.remote]);
    assert_eq!(results(&two.purge(&two.a, 0)), ended("origin", "done"));
}

// REQ-PRIV-002: a name that leads to another repository now, which knows nothing of the session. It is said that the earlier
// one is not reached.
#[test]
fn a_name_that_leads_elsewhere_has_nothing() {
    for git_program in gits() {
        for has_ledger in [false, true] {
            let two = Two::with_session("all", git_program.clone());
            let elsewhere = Two::sharing("all", git_program.clone());
            if has_ledger {
                elsewhere.a.did("codex:9", "of others", 1, "HEAD");
                elsewhere.sync(&elsewhere.a, &[], 0);
            }
            let there = elsewhere.refs();
            git(
                &two.a.code,
                &["remote", "set-url", "origin", &elsewhere.remote],
            );
            let ran = two.run(&two.a, &["purge", SESSION]);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
            let line = format!(
                "origin: nothing there  ({}). A copy at an earlier URL of that name is not reached.",
                elsewhere.remote
            );
            assert!(ran.out.lines().any(|said| said == line), "{}", ran.out);
            assert_eq!(two.a.waits(SESSION), []);
            assert_eq!(elsewhere.refs(), there);
        }
    }
}

// REQ-PRIV-002, REQ-NFR-007: a file that cannot be read is never taken for none. Every sync and fetch says it, the status too. A
// purge writes a damaged one anew, with the remotes looked up again, and does nothing at all beside one of a newer version.
#[test]
fn a_file_that_cannot_be_read_is_said() {
    for (content, is_newer) in [("{", false), (r#"{"t":"purging","v":9}"#, true)] {
        let two = Two::with_session("all", gits()[0].clone());
        let note = two.a.note(SESSION);
        crate::write(&note, content.as_bytes());
        for command in ["sync", "fetch"] {
            let ran = two.run(&two.a, &[command]);
            assert_eq!(ran.status, 0);
            let words = "a deletion is waiting that cannot be read";
            assert!(
                ran.err.contains(words) && ran.err.contains(&note),
                "{ran:?}"
            );
        }
        assert!(two.a.ok(&["status"]).contains("1 session not deleted"));
        two.a.refused(&["purge", SESSION, "--give-up", "origin"]);
        if is_newer {
            let (before, there) = (two.a.everything(), two.refs());
            let said = two.a.refused(&["purge", SESSION]);
            assert!(said.contains("newer gitregister"), "{said}");
            assert_eq!((two.a.everything(), two.refs()), (before, there));
            continue;
        }
        let done = two.purge(&two.a, 0);
        assert_eq!(results(&done), ended("origin", "done"));
        assert!(!two.has_marker());
        two.a.is_rid();
    }
}

// REQ-PRIV-002: each remote is done for itself. One that is away holds nothing back.
#[test]
fn one_remote_that_fails_does_not_stop_the_others() {
    let two = Two::with_session("all", gits()[0].clone());
    let second = two.a.dir.at("second.git");
    git("/", &["init", "-q", "--bare", &second]);
    git(&two.a.code, &["remote", "add", "alpha", &second]);
    git(&two.a.code, &["push", "-q", "alpha", "main"]);
    two.a.ok(&["share", "alpha", "ledger"]);
    two.a.ok(&["sync", "alpha"]);
    fs::rename(&second, format!("{second}.away")).unwrap();
    let done = two.purge(&two.a, 2);
    let all = [ended("alpha", "unreachable"), ended("origin", "done")].concat();
    assert_eq!(results(&done), all);
    assert_eq!(two.a.waits(SESSION), waiting("alpha", "unreachable"));
    // A sync of one remote leaves what waits for another.
    let one = about(&two.run(&two.a, &["sync", "origin", "--json"]), "origin");
    assert!(one.get("error").is_none());
    assert_eq!(two.a.waits(SESSION), waiting("alpha", "unreachable"));
    fs::rename(format!("{second}.away"), &second).unwrap();
    two.a.ok(&["sync"]);
    assert_eq!(two.a.waits(SESSION), []);
}

// REQ-PRIV-002, REQ-SYNC-005: a remote that lost its ledger and still has the transcript is not taken for one that has
// nothing. The deletion waits for what the user decides about the ledger, and is done with that.
#[test]
fn a_remote_that_lost_its_ledger_is_not_done() {
    for wish in ["--accept", "--restore"] {
        let two = Two::with_session("all", gits()[0].clone());
        git(&two.remote, &["update-ref", "-d", LEDGER_REF]);
        let done = two.purge(&two.a, 2);
        assert_eq!(results(&done), ended("origin", "unfit"));
        assert_eq!(two.a.waits(SESSION), waiting("origin", "unfit"));
        assert!(two.has_marker() && !two.a.holds(MARKER));
        let ran = two.run(&two.a, &["sync", "origin", wish]);
        assert_eq!(ran.status, 0, "{wish} {}{}", ran.out, ran.err);
        assert!(
            ran.out.contains("  deletion of codex:1: done\n"),
            "{}",
            ran.out
        );
        assert_eq!((two.a.waits(SESSION), two.has_marker()), (vec![], false));
        assert_eq!(two.tombstones().len(), 1);
    }
}

// REQ-PRIV-002, REQ-SYNC-004: whether a remote is fit is looked at again just before each push.
#[test]
fn a_remote_that_is_not_fit_any_more_gets_nothing() {
    let two = Two::with_session("all", gits()[0].clone());
    let there = two.refs();
    let code = two.a.code.clone();
    let mut machine = two.machine(&two.a);
    let mut imports = 0;
    machine.meanwhile = Some(Box::new(move || {
        imports += 1;
        // The first commit is that of this clone, and the second the one to be published.
        if imports == 2 {
            git(&code, &["config", "remote.origin.mirror", "true"]);
        }
    }));
    let done = purge_on(&mut machine, SESSION, 2);
    assert!(!machine.git.iter().any(|line| line.contains(" push ")));
    assert_eq!(results(&done), ended("origin", "unfit"));
    assert_eq!(two.refs(), there);
}

// REQ-PRIV-002, REQ-SYNC-004: a remote that leads to another place just before the push is looked at again, and what is said
// is about the place where the session was deleted.
#[test]
fn a_remote_that_moves_meanwhile_is_looked_at_again() {
    let two = Two::with_session("all", gits()[0].clone());
    let there = two.refs();
    let moved = two.a.dir.at("moved.git");
    crate::copy(&two.remote, &moved);
    let (code, url) = (two.a.code.clone(), moved.clone());
    let mut machine = two.machine(&two.a);
    let mut imports = 0;
    machine.meanwhile = Some(Box::new(move || {
        imports += 1;
        if imports == 2 {
            git(&code, &["remote", "set-url", "origin", &url]);
        }
    }));
    let done = purge_on(&mut machine, SESSION, 0);
    assert_eq!(results(&done), ended("origin", "done"));
    let urls = list(&done, "remotes")[0].get("urls").unwrap().clone();
    assert_eq!(list(&urls, "push"), [Json::String(moved.clone())]);
    assert_eq!(two.refs(), there);
    let left = git(&moved, &["for-each-ref", "refs/register/sessions"]);
    assert!(!left.contains(&crate::sync::session_name(SESSION)));
}

// REQ-PRIV-002: the tombstone goes before the transcript. A remote that refuses the ledger keeps the ref of the session, although
// it would let that go.
#[test]
fn a_remote_that_refuses_the_tombstone_keeps_the_rest() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        two.hook("update", &format!("test \"$1\" != {LEDGER_REF}"));
        let done = two.purge(&two.a, 2);
        assert_eq!(results(&done), ended("origin", "refused"));
        assert_eq!(two.tombstones(), [""; 0]);
        assert!(two.session_on_remote(SESSION).is_some());
    }
}

/// A commit without a ledger in it.
fn no_ledger(repository: &str) -> String {
    let tree = git(repository, &["mktree", "--missing"]);
    let args = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
    let make = ["commit-tree", "-m", "other", tree.trim()];
    let commit = git(repository, &[&args[..], &make].concat());
    commit.trim().to_string()
}

// REQ-PRIV-002: the ledger that is there now cannot be read, so it may name the session. That is not nothing.
#[test]
fn a_ledger_that_cannot_be_read_is_not_nothing() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let commit = no_ledger(&two.remote);
        git(&two.remote, &["update-ref", LEDGER_REF, &commit]);
        let name = crate::sync::session_name(SESSION);
        git(&two.remote, &["update-ref", "-d", &name]);
        let done = two.purge(&two.a, 2);
        assert_eq!(results(&done), ended("origin", "unfit"));
        assert_eq!(two.a.waits(SESSION), waiting("origin", "unfit"));

        // The same for what the store keeps of a remote: it is visited, and what is there decides.
        let two = Two::with_session("all", gits()[0].clone());
        let store = two.a.store();
        let commit = no_ledger(&store);
        let kept = "refs/register/remotes/origin/ledger";
        git(&store, &["update-ref", kept, &commit]);
        let kept = kept.replace("ledger", &name["refs/register/".len()..]);
        git(&store, &["update-ref", "-d", &kept]);
        let out = two.a.ok(&["purge", SESSION, "--dry-run"]);
        assert!(out.contains("origin: would be visited"), "{out}");
    }
}
