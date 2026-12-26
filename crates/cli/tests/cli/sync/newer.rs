//! Records of a newer gitregister in a ledger that a remote lost (ARCHITECTURE section 5.5, `--restore`). This version cannot know
//! whom they are about, whatever they name.

use std::rc::Rc;

use super::history::{in_step, mirror};
use super::races::on_consent;
use super::restore::is_refused_for;
use super::*;

/// Adds to the ledger of the remote what a newer gitregister recorded: a session `codex:2` that `codex:1` started.
fn plant_newer_child(two: &Two) {
    let ledger = two.refs()[0].1.clone();
    let id = key("codex:2").id().as_str().to_string();
    let newer =
        "{\"new\":1,\"parent\":\"codex:1\",\"session\":\"codex:2\",\"t\":\"session\",\"v\":2}";
    let there = two.records_on_remote().into_iter();
    let there = there.map(|path| {
        let blob = format!("{ledger}:{path}");
        let content = git(&two.remote, &["cat-file", "blob", &blob]);
        file(path, content)
    });
    let path = plant::record_path("sessions", &id, newer.as_bytes());
    let mut files: Vec<File> = vec![ledger_format(), file(path, newer)];
    files.extend(there);
    let parent = CommitId::new(&ledger).unwrap();
    let id = plant::commit_at(&two.remote, 2, "records\n", Some(&parent), &files);
    plant::point(&two.remote, LEDGER_REF, id.as_str());
}

/// A remote that had the record, and a clone in which the sessions `codex:1`, `codex:2` and `codex:9` ran after.
fn with_newer_child(git_program: PathBuf) -> Two {
    let two = Two::sharing("all", git_program);
    two.a.did("codex:3", "three", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    plant_newer_child(&two);
    two.sync(&two.a, &[], 0);
    two.a.did("codex:1", "one", 1, "HEAD");
    two.a.did("codex:2", "two", 1, "HEAD");
    two.a.did("codex:9", "nine", 1, "HEAD");
    two
}

const SAYS: &[&str] = &["1 record", "newer gitregister"];

// REQ-PRIV-004, REQ-NFR-007: the private session can be the parent that the record names, the session that it names, or one that it
// says nothing of. The dry run says the same.
#[test]
fn a_newer_record_waits_while_any_session_is_private() {
    for git_program in gits() {
        for private in ["codex:1", "codex:2", "codex:9"] {
            let two = with_newer_child(git_program.clone());
            mirror(&two);
            for session in ["codex:1", "codex:2", "codex:3", "codex:9"] {
                let word = if session == private {
                    "private"
                } else {
                    "allow"
                };
                two.a.ok(&[word, session]);
            }
            is_refused_for(&two, &two.a, &["--dry-run"], SAYS);
            is_refused_for(&two, &two.a, &[], SAYS);
            assert!(two.refs().is_empty(), "{private}");
            let dry = two.run(&two.a, &["sync", "origin", "--restore", "--dry-run"]);
            let ran = two.run(&two.a, &["sync", "origin", "--restore"]);
            assert_eq!((dry.status, &dry.err), (2, &ran.err), "{private}");
            assert_eq!(dry.out, ran.out);
            assert!(two.refs().is_empty(), "{private}");
        }
    }
}

// REQ-PRIV-004: nothing keeps it here when each session may be shared.
#[test]
fn a_newer_record_goes_back_when_every_session_may_go() {
    let two = with_newer_child(gits()[0].clone());
    mirror(&two);
    two.a.ok(&["private", "codex:1"]);
    is_refused_for(&two, &two.a, &[], SAYS);
    two.a.ok(&["allow", "codex:1"]);
    let one = two.sync(&two.a, &["--restore"], 0);
    let newer = one
        .get("records")
        .map(|records| number(records, "newerFormat"));
    assert_eq!(newer, Some(1), "{one:?}");
}

// REQ-PRIV-004, REQ-SYNC-001: a new repository under the old name never had the record.
#[test]
fn a_new_repository_gets_no_newer_record_while_a_session_is_private() {
    for private in ["codex:1", "codex:2"] {
        let two = with_newer_child(gits()[0].clone());
        two.a.ok(&["private", private]);
        let other = two.a.dir.at("other.git");
        git("/", &["init", "-q", "--bare", &other]);
        git(&two.a.code, &["remote", "set-url", "origin", &other]);
        two.a.ok(&["share", "origin", "all"]);
        is_refused_for(&two, &two.a, &["--dry-run"], SAYS);
        is_refused_for(&two, &two.a, &[], SAYS);
        assert!(refs(&other, "refs/").is_empty(), "{private}");
    }
}

// REQ-NFR-008, REQ-SYNC-006: the note about the accepted ledger is damaged or gone after the ledger went back, while the user decides
// about another session. The run starts again, and does not say that nothing was sent or that there was nothing to restore.
#[test]
fn a_note_that_is_lost_during_a_restore_denies_nothing() {
    for is_gone in [false, true] {
        let two = in_step(gits()[0].clone());
        two.a.did("codex:2", "two", 1, "HEAD");
        mirror(&two);
        let two = Rc::new(two);
        let others = Rc::clone(&two);
        let mut machine = two.machine(&two.a);
        on_consent(&mut machine, move |count| {
            if count != 3 {
                return;
            }
            assert_eq!(others.refs().len(), 1);
            let of = &others.a;
            of.ok(&["private", "codex:2"]);
            let trusted = format!("{}/state/remotes/origin/trusted", of.register());
            if is_gone {
                fs::remove_file(trusted).unwrap();
                for (name, _) in refs(&of.store(), "refs/register/remotes/") {
                    git(of.store(), &["update-ref", "-d", &name]);
                }
            } else {
                fs::write(trusted, "x").unwrap();
            }
        });
        let ran = run_on(&["sync", "origin", "--restore"], &mut machine);
        assert_eq!(ran.status, if is_gone { 0 } else { 2 }, "{}", ran.err);
        assert!(ran.out.contains("  sent: 1 link"), "{}", ran.out);
        let said = format!("{}{}", ran.out, ran.err);
        for denies in ["nothing was sent", "nothing to restore"] {
            assert!(!said.contains(denies), "{is_gone}: {said}");
        }
    }
}
