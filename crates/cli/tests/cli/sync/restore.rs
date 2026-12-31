//! What `--restore` puts back, and what stays here although the remote had it (ARCHITECTURE section 5.5).

use std::rc::Rc;

use super::history::{in_step, mirror};
use super::races::on_consent;
use super::*;
use crate::recorded::tombstone;

/// What happens in a clone.
type Does = fn(&Fixture);

/// Records a session that `parent` started, and links it to the head.
fn did_below(of: &Fixture, session: &str, parent: &str) {
    let id = |session: &str| session.split_once(':').unwrap().1.to_string();
    let own = format!("\"session\":\"{}\"", id(session));
    let both = format!("{own},\"parent\":\"{}\"", id(parent));
    let text = of.worked_here(session, "child", 1).replacen(&own, &both, 1);
    of.put_at(text, 1_790_000_500);
    let ran = of.import();
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    of.ok(&["link", "HEAD", session]);
}

/// The commits that the clone keeps of the sessions of the remote.
fn sessions_kept(of: &Fixture) -> Vec<String> {
    let kept = of.kept().into_iter();
    let kept = kept.filter(|(name, _)| name != LEDGER_REF);
    kept.map(|(_, id)| id).collect()
}

/// Puts another entry for the state of `codex:1` beside the one that is there.
fn describe_twice(of: &Fixture) {
    let ledger = of.ledger();
    let entry = ledger.records_under("sessions/").next().unwrap().1;
    let entry = String::from_utf8(entry.bytes().to_vec()).unwrap();
    let changed = entry.replacen("\"redactions\":0", "\"redactions\":1", 1);
    assert_ne!(changed, entry);
    let id = key("codex:1").id().as_str().to_string();
    of.plant(&[(&format!("sessions/{id}"), &changed)]);
}

fn purge_in_a_newer_format(of: &Fixture) {
    let id = key("codex:1").id().as_str().to_string();
    let newer = "{\"session\":\"codex:1\",\"t\":\"tombstone\",\"v\":2}";
    of.plant(&[(&format!("tombstones/{id}"), newer)]);
}

fn go_on_without_a_push(of: &Fixture) {
    of.committed("local");
    of.ok(&["link", "HEAD", "codex:1"]);
}

// REQ-PRIV-001, REQ-SYNC-005: what is sent cannot be taken back, so `--restore` holds back what a plain run holds back, and
// says so in the same words.
#[test]
fn what_a_plain_run_holds_back_is_not_put_back() {
    let below: Does = |of| did_below(of, "codex:2", "codex:1");
    let purge: Does = |of| of.add(vec![tombstone("codex:1", None)]);
    let nothing: Does = |_| {};
    let cases: [(Does, Does, &str); 4] = [
        (nothing, purge_in_a_newer_format, "session newer format"),
        (below, purge, "session purged"),
        (nothing, describe_twice, "snapshot conflict"),
        (nothing, go_on_without_a_push, "session pending work"),
    ];
    for (before, after, why) in cases {
        let two = Two::sharing("all", gits()[0].clone());
        two.a.did("codex:1", "one", 1, "HEAD");
        before(&two.a);
        two.sync(&two.a, &[], 0);
        after(&two.a);
        mirror(&two);
        let dry = two.sync(&two.a, &["--restore", "--dry-run"], 0);
        assert!(two.refs().is_empty());
        let one = two.sync(&two.a, &["--restore"], 0);
        assert!(held(&one).contains(&why.to_string()), "{why}: {one:?}");
        assert_eq!(transcripts(&one), [""; 0], "{why}");
        assert_eq!(two.refs().len(), 1, "{why}: {:?}", two.refs());
        for name in ["records", "transcripts", "refs", "held"] {
            assert_eq!(dry.get(name), one.get(name), "{why}: {name}");
        }
        let plain = two.sync(&two.a, &[], 0);
        assert_eq!(held(&plain), held(&one), "{why}");
        assert_eq!(two.refs().len(), 1, "{why}");
    }
}

// REQ-PRIV-001, REQ-SYNC-005: a state that a newer one replaced and one that was scrubbed are not on their way to the remote for
// a moment either. What is current goes from what this clone has itself.
#[test]
fn a_state_that_is_no_longer_current_is_not_put_back() {
    for is_scrubbed in [false, true] {
        let two = Two::sharing("all", gits()[0].clone());
        two.a.did("codex:1", "one", 1, "HEAD");
        let mut current = two.a.snapshots("codex:1");
        two.b.did("codex:1", "other", 2, "HEAD");
        let of_other = two.b.snapshots("codex:1");
        two.sync(&two.a, &[], 0);
        if is_scrubbed {
            two.sync(&two.b, &[], 0);
            two.sync(&two.a, &[], 0);
            assert_eq!(two.snapshots_on_remote("codex:1").len(), 2);
            two.a.add(vec![tombstone("codex:1", Some(&of_other[0]))]);
        } else {
            two.a.did("codex:1", "one", 3, "HEAD");
            current = two.a.snapshots("codex:1");
            two.hook(
                "update",
                "case \"$1\" in refs/register/sessions/*) exit 1;; esac",
            );
            two.sync(&two.a, &[], 2);
            fs::remove_file(format!("{}/hooks/update", two.remote)).unwrap();
        }
        let old = sessions_kept(&two.a);
        assert_eq!(old.len(), 1);
        mirror(&two);
        let mut machine = two.machine(&two.a);
        let one = two.sync_on(&mut machine, &["--restore"], 0);
        assert_eq!(transcripts(&one), ["codex:1"]);
        let pushes = machine.git.iter().filter(|line| line.contains(" push "));
        let pushes: Vec<&String> = pushes.collect();
        assert!(
            pushes.len() == 2 + usize::from(is_scrubbed)
                && !pushes.iter().any(|line| line.contains(&old[0])),
            "{is_scrubbed}: {pushes:#?}"
        );
        let current: Vec<&str> = current.iter().map(|one| one.as_str()).collect();
        assert_eq!(two.snapshots_on_remote("codex:1"), current);
    }
}

// REQ-LEDGER-005: whoever has it can restore it, also what somebody else recorded.
#[test]
fn what_others_recorded_comes_back_too() {
    let two = in_step(gits()[0].clone());
    two.b.knows_the_transcripts(&two.remote);
    let before = two.refs();
    mirror(&two);
    let one = two.sync(&two.b, &["--restore"], 0);
    assert_eq!(transcripts(&one), ["codex:1"]);
    assert_eq!(two.refs(), before);
}

/// `--restore` sends nothing and names these sessions and the two ways on.
#[track_caller]
pub(super) fn is_refused_for(two: &Two, of: &Fixture, more: &[&str], sessions: &[&str]) {
    let one = two.sync(of, &[&["--restore"], more].concat(), 2);
    assert_eq!(ends(&one), as_ends("missing", "not tried"));
    let error = text(&one, "error");
    for says in [
        sessions,
        &[
            "'gitregister allow <session>' permits sharing",
            "'gitregister sync --accept origin'",
        ],
    ]
    .concat()
    {
        assert!(error.contains(says), "{says}: {error}");
    }
    assert_eq!((sent(&one), transcripts(&one).len()), ([0; 4], 0));
}

// REQ-PRIV-004: nothing about a session that is private now is shared, and a remote that lost its ledger does not have it. A
// commit goes whole or not at all, so nothing goes until the user decides.
#[test]
fn a_ledger_with_a_session_that_is_private_now_is_not_put_back() {
    for level in ["all", "ledger"] {
        let two = Two::sharing(level, gits()[0].clone());
        two.a.did("codex:1", "one", 1, "HEAD");
        did_below(&two.a, "codex:2", "codex:1");
        two.a.did("codex:3", "three", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        mirror(&two);
        // What is kept private covers what it started.
        two.a.ok(&["private", "codex:1"]);
        is_refused_for(&two, &two.a, &["--dry-run"], &["codex:1", "codex:2"]);
        is_refused_for(&two, &two.a, &[], &["codex:1", "codex:2"]);
        assert!(two.refs().is_empty());
        let one = two.sync(&two.a, &["--restore"], 2);
        assert!(!text(&one, "error").contains("codex:3"));

        // A state that cannot be read counts as private.
        let id = key("codex:1").id().as_str().to_string();
        let state = format!("{}/state/sharing/{id}", two.a.register());
        fs::write(&state, "x").unwrap();
        is_refused_for(&two, &two.a, &[], &["codex:1"]);
        assert!(two.refs().is_empty());

        // The two ways on.
        let copy = two.a.dir.at("copy.git");
        crate::copy(&two.remote, &copy);
        two.a.ok(&["allow", "codex:1"]);
        two.sync(&two.a, &["--restore"], 0);
        assert_eq!(two.records_on_remote().len(), 6);
        fs::remove_dir_all(&two.remote).unwrap();
        crate::copy(&copy, &two.remote);
        two.a.ok(&["private", "codex:1"]);
        let one = two.sync(&two.a, &["--accept"], 0);
        assert_eq!(sent(&one), [1, 1, 0, 0]);
        let id = key("codex:3").id().as_str().to_string();
        let records = two.records_on_remote();
        let of_sessions = records.iter().filter(|path| path.starts_with("sessions/"));
        assert!(of_sessions.clone().count() == 1 && records.len() == 2);
        assert!(of_sessions.clone().all(|path| path.contains(&id)));
    }
}

/// A session that wrote outside the clone too, linked to the head.
fn did_elsewhere_too(of: &Fixture, session: &str) {
    let edit = "{\"kind\":\"tool\",\"tool\":{\"name\":\"Edit\",\"args\":{\"path\":\"/elsewhere/a\"}},\"files\":[\"/elsewhere/a\"]}\n";
    of.imported(&(of.worked_here(session, "one", 1) + edit));
    of.ok(&["link", "HEAD", session]);
}

// REQ-PRIV-004, REQ-PRIV-005: a session of mixed scope is not shared until the user of this clone allows it, also when somebody else
// did and the remote had it.
#[test]
fn a_ledger_with_a_session_of_mixed_scope_waits_for_allow() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program);
        did_elsewhere_too(&two.a, "codex:1");
        two.a.ok(&["allow", "codex:1"]);
        two.a.did("codex:2", "two", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        two.sync(&two.b, &[], 0);
        two.b.knows_the_transcripts(&two.remote);
        let before = two.refs();
        assert_eq!(before.len(), 3);
        mirror(&two);
        for more in [&["--dry-run"][..], &[]] {
            is_refused_for(&two, &two.b, more, &["codex:1"]);
            assert!(two.refs().is_empty());
        }
        let one = two.sync(&two.b, &["--restore"], 2);
        assert!(!text(&one, "error").contains("codex:2"), "{one:?}");
        two.b.ok(&["allow", "codex:1"]);
        let one = two.sync(&two.b, &["--restore"], 0);
        assert_eq!(transcripts(&one), ["codex:1", "codex:2"]);
        assert_eq!(two.refs(), before);
    }
}

// REQ-PRIV-004, REQ-PRIV-005: it worked elsewhere only after the remote had it. What the remote had says nothing of that.
#[test]
fn a_session_that_worked_elsewhere_since_is_not_put_back() {
    for git_program in gits() {
        let two = in_step(git_program);
        did_elsewhere_too(&two.a, "codex:1");
        mirror(&two);
        is_refused_for(&two, &two.a, &[], &["codex:1"]);
        assert!(two.refs().is_empty());
    }
}

// REQ-PRIV-004, REQ-NFR-007: a link of a newer version can be about a session that is not shared, so the ledger with it stays
// while there is one, and the message says what to do.
#[test]
fn a_record_that_cannot_be_read_waits_while_a_session_is_not_shared() {
    let two = Two::sharing("all", gits()[0].clone());
    let commit = crate::make::commit(5);
    let commit = commit.as_str();
    let newer = format!("{{\"commit\":\"{commit}\",\"new\":1,\"t\":\"link\",\"v\":2}}");
    let path = plant::record_path("links", commit, newer.as_bytes());
    let files = [ledger_format(), file(path, newer)];
    let id = plant::commit_at(&two.remote, 1, "records\n", None, &files);
    plant::point(&two.remote, LEDGER_REF, id.as_str());
    let before = two.refs();
    two.sync(&two.a, &[], 0);
    mirror(&two);
    did_elsewhere_too(&two.a, "codex:1");
    is_refused_for(
        &two,
        &two.a,
        &[],
        &["1 record", "newer gitregister", "codex:1"],
    );
    for key in ["codex:2", "codex:3"] {
        two.a.did(key, "kept here", 1, "HEAD");
        two.a.ok(&["private", key]);
    }
    is_refused_for(&two, &two.a, &[], &["codex:1", "codex:2", "codex:3"]);
    assert!(two.refs().is_empty());
    for key in ["codex:1", "codex:2", "codex:3"] {
        two.a.ok(&["allow", key]);
    }
    let mut machine = two.machine(&two.a);
    two.sync_on(&mut machine, &["--restore"], 0);
    // The plain run after it names that commit as the one that it expects.
    let old = format!("{}^0:", before[0].1);
    let is_back = |line: &&String| line.contains(" push ") && line.contains(&old);
    assert_eq!(machine.git.iter().filter(is_back).count(), 1);
}

// REQ-PRIV-004, REQ-SYNC-001: a new repository under the old name never had the session.
#[test]
fn a_new_repository_gets_nothing_of_a_session_that_is_private_now() {
    let two = in_step(gits()[0].clone());
    two.a.ok(&["private", "codex:1"]);
    let before = two.refs();
    let other = two.a.dir.at("other.git");
    git("/", &["init", "-q", "--bare", &other]);
    git(&two.a.code, &["remote", "set-url", "origin", &other]);
    two.a.ok(&["share", "origin", "all"]);
    is_refused_for(&two, &two.a, &[], &["codex:1"]);
    assert!(refs(&other, "refs/").is_empty());
    assert_eq!(two.refs(), before);
    assert_eq!(two.a.error(), None);
}

// REQ-NFR-009, REQ-SYNC-001: an old Git in a partial clone cannot be asked which commits are published, so nothing goes, and what
// others shared is taken all the same.
#[test]
fn an_old_git_in_a_partial_clone_receives_and_sends_nothing() {
    let Some(old) = gits().get(1).cloned() else {
        return;
    };
    let mut two = Two::sharing("all", gits()[0].clone());
    let of = two.partial();
    of.ok(&["share", "origin", "all"]);
    two.b.did("codex:9", "theirs", 1, "HEAD");
    two.sync(&two.b, &[], 0);
    of.did("codex:1", "one", 1, "HEAD");
    let before = two.refs();
    two.git = old;
    let one = two.sync(&of, &[], 2);
    assert_eq!(ends(&one), as_ends("merged", "not tried"));
    assert!(text(&one, "error").contains("Git 2.45"), "{one:?}");
    assert_eq!((two.refs(), of.error()), (before, None));
    assert_eq!(of.ledger().sessions().len(), 2);
    let one = two.sync(&of, &[], 2);
    assert_eq!(ends(&one), as_ends("unchanged", "not tried"));

    mirror(&two);
    let mut machine = two.machine(&of);
    let one = two.sync_on(&mut machine, &["--restore"], 2);
    assert_eq!(ends(&one), as_ends("missing", "not tried"));
    assert!(text(&one, "error").contains("Git 2.45"), "{one:?}");
    assert_eq!((sent(&one), two.refs()), ([0; 4], vec![]));
    assert!(!machine.git.iter().any(|line| line.contains(" push ")));
}

// REQ-SYNC-001, REQ-PRIV-004: what the user decides while the ledger goes back holds, and the run starts again from it.
#[test]
fn what_the_user_decides_during_a_restore_holds() {
    let decides = |arguments: &'static [&'static str], at: usize, status: u8| {
        let two = in_step(gits()[0].clone());
        mirror(&two);
        let a = two.a.code.clone();
        let mut machine = two.machine(&two.a);
        on_consent(&mut machine, move |count| {
            if count == at {
                let ran = run_on(arguments, real(&a));
                assert_eq!(ran.status, 0, "{}", ran.err);
            }
        });
        let ran = run_on(&["sync", "origin", "--json", "--restore"], &mut machine);
        assert_eq!(ran.status, status, "{}{}", ran.out, ran.err);
        assert!(!ran.err.contains("nothing to restore"), "{}", ran.err);
        (about(&ran, "origin"), two)
    };
    // Before the push of the ledger.
    let (one, two) = decides(&["private", "codex:1"], 2, 2);
    assert!(text(&one, "error").contains("codex:1"), "{one:?}");
    assert!(two.refs().is_empty());
    let (one, two) = decides(&["share", "origin", "ledger"], 2, 0);
    assert_eq!((sent(&one), transcripts(&one).len()), ([1, 1, 0, 0], 0));
    assert_eq!(two.refs().len(), 1);
    // Before the push of the transcript. The settings are read before the consent, so what `share` says while that is read
    // counts for the push after.
    let (one, two) = decides(&["private", "codex:1"], 3, 0);
    assert_eq!((sent(&one), transcripts(&one).len()), ([1, 1, 0, 0], 0));
    assert_eq!(
        (two.refs().len(), held(&one)),
        (1, vec!["session private".into()])
    );
    let (one, two) = decides(&["share", "origin", "none"], 2, 0);
    assert_eq!(text(&one, "published"), "not shared");
    assert_eq!((sent(&one), two.refs().len()), ([1, 1, 0, 0], 1));
}

// REQ-PRIV-004: a session that another decision was made about does not keep the rest from coming back.
#[test]
fn a_decision_about_one_session_does_not_keep_the_others() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.a.did("codex:2", "two", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    two.sync(&two.b, &[], 0);
    two.b.knows_the_transcripts(&two.remote);
    mirror(&two);
    // Only what the store keeps of the remote has the transcripts.
    let b = two.b.code.clone();
    let mut machine = two.machine(&two.b);
    on_consent(&mut machine, move |count| {
        if count == 3 {
            assert_eq!(run_on(&["private", "codex:1"], real(&b)).status, 0);
        }
    });
    let one = two.sync_on(&mut machine, &["--restore"], 0);
    assert_eq!(transcripts(&one), ["codex:2"]);
    assert_eq!(two.session_on_remote("codex:1"), None);
    assert_eq!(two.refs().len(), 2);
}

// REQ-PRIV-004, REQ-SYNC-005: somebody purged a session on top of the ledger that came back, before the transcripts went. The run
// takes that in first, and nothing of the session goes there again.
#[test]
fn what_others_decide_during_a_restore_holds() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.a.did("codex:2", "two", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    two.sync(&two.b, &[], 0);
    two.b.knows_the_transcripts(&two.remote);
    let old = two.session_on_remote("codex:1").unwrap();
    mirror(&two);
    let mut machine = two.machine(&two.b);
    let two = Rc::new(two);
    let others = Rc::clone(&two);
    on_consent(&mut machine, move |count| {
        if count == 3 {
            others.a.add(vec![tombstone("codex:1", None)]);
            others.sync(&others.a, &[], 0);
            // This starts the run again.
            let ran = run_on(&["private", "codex:2"], real(&others.b.code));
            assert_eq!(ran.status, 0, "{}", ran.err);
        }
    });
    let one = two.sync_on(&mut machine, &["--restore"], 0);
    assert_eq!(transcripts(&one), [""; 0]);
    let pushes = machine.git.iter().filter(|line| line.contains(" push "));
    assert_eq!(pushes.filter(|line| line.contains(&old)).count(), 0);
    assert_eq!(two.session_on_remote("codex:1"), None);
}

// REQ-SYNC-006: the ledger is back when the remote refuses the transcripts, and the document names it.
#[test]
fn a_ledger_that_is_back_is_named_when_the_rest_is_refused() {
    let two = in_step(gits()[0].clone());
    let ledger = two.refs()[0].clone();
    assert_eq!(ledger.0, LEDGER_REF);
    two.b.knows_the_transcripts(&two.remote);
    mirror(&two);
    let script = "case \"$1\" in refs/register/sessions/*) exit 1;; esac";
    two.hook("update", script);
    let one = two.sync(&two.b, &["--restore"], 2);
    assert_eq!(text(&one, "published"), "refused");
    assert_eq!(
        (text(&one, "ledger"), two.refs()),
        (ledger.1.clone(), vec![ledger])
    );
}
