//! What becomes of the refs of sessions on the remote (ARCHITECTURE section 5.5, step 7).

use super::*;
use crate::make;
use crate::plant::session_format;
use crate::recorded::tombstone;

/// Points the ref of a session on the remote at a tree with these files.
fn put(two: &Two, session: &str, files: &[File]) {
    let commit = plant::commit(&two.remote, files);
    plant::point(&two.remote, &session_name(session), commit.as_str());
}

fn refs_changed(one: &Json) -> Vec<String> {
    let all = list(one, "refs").into_iter();
    all.map(|one| {
        format!(
            "{} {}",
            text(one.get("session").unwrap(), "key"),
            text(&one, "action")
        )
    })
    .collect()
}

// REQ-SYNC-005, REQ-PRIV-001: a scrub reaches the remote, and what other clones keep of it, at both levels and for a session
// that is private by now. A ref that has nothing left goes.
#[test]
fn what_is_no_longer_current_leaves_the_remote() {
    for git_program in gits() {
        for level in ["all", "ledger"] {
            let two = Two::sharing("all", git_program.clone());
            // Two states of one session that no entry replaces: each clone made one.
            two.a.did("codex:1", "one", 1, "HEAD");
            two.b.did("codex:1", "other", 2, "HEAD");
            two.sync(&two.a, &[], 0);
            two.sync(&two.b, &[], 0);
            two.sync(&two.a, &[], 0);
            assert_eq!(two.snapshots_on_remote("codex:1").len(), 2);
            assert_eq!(two.a.kept(), two.refs());
            let snapshots = two.a.snapshots("codex:1");
            two.a.add(vec![tombstone("codex:1", Some(&snapshots[0]))]);
            two.a.ok(&["private", "codex:1"]);
            two.a.ok(&["share", "origin", level]);
            let dry = two.sync(&two.a, &["--dry-run"], 0);
            let one = two.sync(&two.a, &[], 0);
            assert_eq!(sent(&one), [0, 0, 0, 1], "{level}");
            assert_eq!(refs_changed(&one), ["codex:1 rewritten"]);
            for name in ["records", "transcripts", "refs", "held"] {
                assert_eq!(dry.get(name), one.get(name), "{name}");
            }
            assert_eq!(two.snapshots_on_remote("codex:1"), [snapshots[1].as_str()]);
            assert_eq!(two.a.kept(), two.refs());

            // The other clone takes the tombstone. What it kept of the remote with that state in it goes first.
            let before = two.b.kept();
            assert!(
                before
                    .iter()
                    .any(|(name, _)| *name == session_name("codex:1"))
            );
            let fetched = two.run(&two.b, &["fetch"]);
            assert_eq!(fetched.status, 0);
            assert!(two.b.kept().iter().all(|(name, _)| name == LEDGER_REF));

            two.a.learns_of_purge("codex:1");
            let one = two.sync(&two.a, &[], 0);
            assert_eq!(refs_changed(&one), ["codex:1 deleted"]);
            assert_eq!((two.refs().len(), two.a.kept()), (1, two.refs()));
            let one = two.sync(&two.b, &[], 0);
            assert_eq!(ends(&one), as_ends("merged", "nothing to send"));
            assert_eq!((two.refs().len(), two.b.kept()), (1, two.refs()));
        }
    }
}

// REQ-SYNC-005, REQ-PRIV-004: a state that a newer one replaced leaves the remote, when the newer one may not go there: at the level
// `ledger`, and for a session that is private by now.
#[test]
fn a_replaced_state_leaves_the_remote_also_when_nothing_takes_its_place() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program.clone());
        two.a.did("codex:1", "one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        two.a.ok(&["share", "origin", "ledger"]);
        two.a.did("codex:1", "one", 2, "HEAD");
        let one = two.sync(&two.a, &[], 0);
        assert_eq!(refs_changed(&one), ["codex:1 deleted"]);
        assert_eq!((sent(&one), transcripts(&one).len()), ([0, 1, 0, 0], 0));
        assert_eq!((two.refs().len(), two.a.kept()), (1, two.refs()));

        let two = Two::sharing("all", git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        // The entry of the newer state is there, and its transcript is not.
        two.a.did("codex:1", "one", 2, "HEAD");
        let old = two.session_on_remote("codex:1");
        two.hook(
            "update",
            "case \"$1\" in refs/register/sessions/*) exit 1;; esac",
        );
        two.sync(&two.a, &[], 2);
        fs::remove_file(format!("{}/hooks/update", two.remote)).unwrap();
        assert!(old.is_some() && two.session_on_remote("codex:1") == old);
        two.a.ok(&["private", "codex:1"]);
        let one = two.sync(&two.a, &[], 0);
        assert_eq!(refs_changed(&one), ["codex:1 deleted"]);
        assert_eq!(held(&one), ["session private"]);
        assert_eq!((two.refs().len(), two.a.kept()), (1, two.refs()));
    }
}

// REQ-SYNC-005: a ref that has not all of its objects cannot be replaced by this clone, because it does not have what it would replace.
// What was selected for it is held back.
#[test]
fn a_ref_that_cannot_be_fetched_holds_its_transcript_back() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    // The ref stands for a file, and Git makes a ref of the register to anything.
    let blob = plant::git_with(&two.remote, &["hash-object", "-w", "--stdin"], b"x");
    let blob = blob.trim().to_string();
    plant::point(&two.remote, &session_name("codex:1"), &blob);
    let mut machine = two.machine(&two.a);
    let one = two.sync_on(&mut machine, &[], 0);
    assert_eq!(held(&one), ["snapshot invalid tree"]);
    assert_eq!((sent(&one), transcripts(&one).len()), ([1, 1, 0, 0], 0));
    assert_eq!(two.session_on_remote("codex:1"), Some(blob));
}

// REQ-SYNC-005: a snapshot that no record describes is left alone while the ledger may have been read too early, and goes when
// it was not.
#[test]
fn a_transcript_without_a_record_is_looked_at_twice() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    two.a.did("codex:2", "two", 1, "HEAD");
    two.a.ok(&["private", "codex:2"]);
    // Only the transcript of a later state has to go, so that no push of the ledger sees that it moved.
    two.a.did("codex:1", "one", 3, "HEAD");
    two.a.ok(&["share", "origin", "ledger"]);
    two.sync(&two.a, &[], 0);
    two.a.ok(&["share", "origin", "all"]);
    // Another clone has pushed the ledger and the transcript after the look of this one.
    let old = refs(&two.remote, LEDGER_REF)[0].1.clone();
    two.b.did("codex:1", "other", 2, "HEAD");
    two.sync(&two.b, &[], 0);
    let new = refs(&two.remote, LEDGER_REF)[0].1.clone();
    plant::point(&two.remote, LEDGER_REF, &old);
    let remote = two.remote.clone();
    let mut machine = two.machine(&two.a);
    // The lock is taken for the first time when the look is over.
    let (back, mut is_done) = (new.clone(), false);
    machine.before_lock = Some(Box::new(move || {
        if !std::mem::replace(&mut is_done, true) {
            plant::point(&remote, LEDGER_REF, &back);
        }
    }));
    let one = two.sync_on(&mut machine, &[], 0);
    assert_eq!(
        (text(&one, "fetched"), number(&one, "tries")),
        ("merged".into(), 2)
    );
    assert_eq!(two.snapshots_on_remote("codex:1").len(), 2);
    assert_eq!(refs(&two.remote, LEDGER_REF)[0].1, new);

    // Now nobody describes it.
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    two.b.did("codex:1", "other", 2, "HEAD");
    let name = session_name("codex:1");
    git(
        two.b.store(),
        &["push", "-q", "-f", &two.remote, &format!("{name}:{name}")],
    );
    two.a.did("codex:1", "one", 3, "HEAD");
    // The store keeps nothing of such a ref: what no record describes can be something that was removed.
    two.hook(
        "update",
        "case \"$1\" in refs/register/sessions/*) exit 1;; esac",
    );
    two.sync(&two.a, &[], 2);
    let there = (name.clone(), two.session_on_remote("codex:1").unwrap());
    assert!(!two.a.kept().contains(&there));
    fs::remove_file(format!("{}/hooks/update", two.remote)).unwrap();
    let ran = two.run(&two.a, &["sync", "origin", "--json"]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(ran.err.contains("that no record describes"), "{}", ran.err);
    let own = two.a.snapshots("codex:1");
    assert_eq!(two.snapshots_on_remote("codex:1"), [own[0].as_str()]);
}

// REQ-SYNC-005: over a record of a newer version nothing is decided.
#[test]
fn a_session_with_a_record_of_a_newer_format_is_left_alone() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    let id = key("codex:1").id().as_str().to_string();
    let newer = "{\"session\":\"codex:1\",\"t\":\"session\",\"v\":2}";
    two.a.plant(&[(&format!("sessions/{id}"), newer)]);
    two.a.did("codex:1", "one", 2, "HEAD");
    let before = two.session_on_remote("codex:1");
    let one = two.sync(&two.a, &[], 0);
    assert!(
        held(&one).contains(&"session newer format".to_string())
            || held(&one).contains(&"ref newer format".to_string()),
        "{:?}",
        held(&one)
    );
    assert_eq!(
        (two.session_on_remote("codex:1"), transcripts(&one).len()),
        (before, 0)
    );
}

// REQ-SYNC-005: a tree of a newer version is not replaced, and a purge deletes it whatever it holds.
#[test]
fn a_tree_of_a_newer_format_stays_until_a_purge() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    put(
        &two,
        "codex:1",
        &[file("format", "gitregister-session 2\n"), file("x", "y")],
    );
    let before = two.session_on_remote("codex:1");
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(held(&one), ["snapshot newer tree"]);
    assert_eq!(
        (sent(&one), two.session_on_remote("codex:1")),
        ([1, 1, 0, 0], before)
    );
    two.a.learns_of_purge("codex:1");
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(refs_changed(&one), ["codex:1 deleted"]);
    assert_eq!(two.session_on_remote("codex:1"), None);
}

// REQ-SYNC-005: a tree that is not valid is replaced when there is something to put there, and said.
#[test]
fn a_tree_that_is_not_valid_is_replaced() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    put(&two, "codex:1", &[session_format(), file("x", "y")]);
    let ran = two.run(&two.a, &["sync", "origin", "--json"]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(
        ran.err.contains("was not valid, and is replaced"),
        "{}",
        ran.err
    );
    assert_eq!(two.snapshots_on_remote("codex:1").len(), 1);
}

// REQ-SYNC-005: two entries for one state cannot both be true, so its content does not go where it is not yet.
#[test]
fn a_state_with_two_entries_is_held_back() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    let snapshot = two.a.snapshots("codex:1")[0].clone();
    let ledger = two.a.ledger();
    let entry = ledger.session(&key("codex:1")).unwrap().entries(&snapshot)[0].clone();
    let text_of = ledger
        .records_under("sessions/")
        .map(|(_, stored)| String::from_utf8(stored.bytes().to_vec()).unwrap())
        .next()
        .unwrap();
    // The same state with another number of redactions.
    let changed = text_of.replacen("\"redactions\":0", "\"redactions\":1", 1);
    assert_ne!(changed, text_of, "{text_of} {entry:?}");
    let id = key("codex:1").id().as_str().to_string();
    two.a.plant(&[(&format!("sessions/{id}"), &changed)]);
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(held(&one), ["snapshot conflict"]);
    assert_eq!(
        (sent(&one), two.session_on_remote("codex:1")),
        ([1, 2, 0, 0], None)
    );
}

// REQ-SYNC-005: many refs go in several pushes, because each takes room on a command line.
#[test]
fn many_transcripts_go_in_several_pushes() {
    let two = Two::sharing("all", gits()[0].clone());
    let head = two.a.id("HEAD");
    let texts: Vec<_> = (0..201)
        .map(|number| make::redacted(&transcript(&format!("codex:{number}"), "x", 1)))
        .collect();
    let mut plan = make::adding(None, Vec::new());
    let mut records = Vec::new();
    for (number, text) in texts.iter().enumerate() {
        let session = format!("codex:{number}");
        let snapshot = make::snapshot(&key(&session), 60, text);
        records.push(make::entry(&snapshot.manifest));
        records.push(crate::recorded::linked(
            &head,
            &session,
            &["tool-commit"],
            None,
        ));
        plan.replace_session(&key(&session), None, vec![snapshot])
            .unwrap();
    }
    let layout = two.a.layout();
    let mut host = real(&two.a.code);
    let mut store = register_host::Store::new(&mut host, &layout, register_host::Limits::default());
    store
        .apply(&plan, register_host::Locked::Unsupported)
        .unwrap();
    two.a.add(records);
    let mut machine = two.machine(&two.a);
    let one = two.sync_on(&mut machine, &[], 0);
    assert_eq!((transcripts(&one).len(), two.refs().len()), (201, 202));
    let pushes = machine.git.iter().filter(|line| line.contains(" push "));
    assert_eq!(pushes.count(), 3);
}

// REQ-SYNC-003, REQ-NFR-008. The remote tree cannot be used and the only state of
// this session here is an empty tree. Nothing can replace it. Tell both facts.
#[test]
fn an_invalid_remote_tree_is_named_even_without_content_here() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    let name = session_name("codex:1");
    let empty = plant::commit(&two.a.store(), &[session_format()]);
    plant::point(&two.a.store(), &name, empty.as_str());
    put(&two, "codex:1", &[file("not-a-session", b"invalid")]);
    let before = two.refs();
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(held(&one), ["snapshot not here", "ref invalid tree"]);
    assert_eq!(two.refs(), before);
}
