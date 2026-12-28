//! A `sync` that ends anywhere and the next one (REQ-SYNC-005, REQ-STORE-007), and a connection that is cut.

use super::signing::signer::{Signer, no_directory};
use super::*;
use crate::copy;
use crate::disturbed::Fault;

/// The tree of the ledger and the refs of the sessions in a repository. The commits of a ledger differ with the time.
fn content(repository: &str) -> String {
    let tree = format!("{LEDGER_REF}^{{tree}}");
    let tree = git(repository, &["rev-parse", &tree]);
    tree + &git(repository, &["for-each-ref", "refs/register/sessions"])
}

/// Whatever call of a run is the last one or fails, the remote has no transcript without the ledger that describes it, and
/// the next run leaves both sides as a run without a fault does. When commits are to be signed, no other one is there.
fn interrupt(fault: Fault, signs: bool) {
    let two = Two::sharing("all", gits()[0].clone());
    two.b.did("codex:9", "theirs", 1, "HEAD");
    two.sync(&two.b, &[], 0);
    two.a.did("codex:1", "one", 1, "HEAD");
    two.a.did("codex:2", "two", 1, "HEAD");
    let signer = signs.then(|| Signer::of(&two.a));
    let register = two.a.register();
    let saved = [
        (register.clone(), two.a.dir.at("saved")),
        (two.remote.clone(), two.a.dir.at("saved.git")),
    ];
    for (from, to) in &saved {
        copy(from, to);
    }
    let start = content(&two.remote);
    let mut machine = Disturbed::new(&two.a.code);
    two.sync_on(&mut machine, &[], 0);
    let calls = machine.calls;
    let expected = (content(&two.remote), content(&two.a.store()));
    // Each push and each call that writes: before them nothing has changed.
    let pushes = machine.git.iter().zip(&machine.of_git);
    let pushes = pushes.filter(|(line, _)| line.contains(" push "));
    let mut faults: BTreeSet<usize> = pushes.map(|(_, at)| *at).collect();
    assert_eq!(faults.len(), 2);
    let first = machine.changes.iter().chain(&faults).min().copied();
    faults.extend(&machine.changes);
    if fault == Fault::EndsAfter {
        // Between them are calls that write a state file or only read. Some of each kind are enough.
        let next: Vec<usize> = faults.iter().map(|at| at + 1).collect();
        faults.extend(next);
        faults.extend((first.unwrap()..=calls).step_by(40));
    }
    drop(machine);
    println!("{} of {calls} calls", faults.len());
    let mut lost_answers = 0;
    for at in faults {
        for (from, to) in &saved {
            copy(to, from);
        }
        let mut machine = Disturbed::new(&two.a.code);
        machine.fault = Some((at, fault));
        let ran = run_on(&["sync", "origin"], &mut machine);
        assert_eq!(ran.status == 0, ran.err.is_empty(), "{at}: {}", ran.err);
        drop(machine);
        let there = two.records_on_remote().len();
        let transcripts = two.refs().len() - 1;
        if let Some(signer) = &signer
            && content(&two.remote) != start
        {
            two.is_signed_well(signer, &two.published()[0]);
        }
        assert!(
            transcripts == 1 || there == 6,
            "{at}: {there} {transcripts}"
        );
        lost_answers += usize::from(content(&two.remote) != start && ran.status == 2);
        let one = two.sync(&two.a, &[], 0);
        let now = (content(&two.remote), content(&two.a.store()));
        assert_eq!(now, expected, "{fault:?} at {at}: {one:?}");
        // Of the refs of others nothing is asked for.
        let mut there = two.refs();
        there.retain(|(name, _)| *name != session_name("codex:9"));
        assert_eq!((two.a.kept(), two.a.error()), (there, None), "{at}");
        if let Some(signer) = &signer {
            two.is_signed_well(signer, &two.published()[0]);
        }
        assert!(no_directory(&two.a), "{at}");
    }
    assert!(lost_answers > 0);
}

// REQ-SYNC-005, REQ-STORE-007
#[test]
fn a_sync_that_ends_anywhere_is_completed_by_the_next_one() {
    interrupt(Fault::EndsAfter, false);
}

// REQ-SYNC-005, REQ-STORE-007
#[test]
fn a_sync_in_which_one_call_fails_is_completed_by_the_next_one() {
    interrupt(Fault::Fails, false);
}

// REQ-SYNC-005, REQ-LEDGER-004, model: Signing (NothingUnsignedLands, NothingStaysOfAKilledRun): the same with a key.
#[test]
fn a_signed_sync_that_ends_anywhere_is_completed_by_the_next_one() {
    interrupt(Fault::EndsAfter, true);
}

// REQ-SYNC-005, REQ-LEDGER-004
#[test]
fn a_signed_sync_in_which_one_call_fails_is_completed_by_the_next_one() {
    interrupt(Fault::Fails, true);
}

// REQ-SYNC-005, REQ-SYNC-006: a connection that is cut while the ledger comes is remembered as the one thing that the
// automatic sync tries again. When it does, everything is taken and the note is gone.
#[test]
fn a_connection_that_was_cut_is_tried_again() {
    let two = Two::sharing("ledger", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    two.b.did("codex:2", "two", 1, "HEAD");
    // The other side answers the look, is gone when it is asked for the ledger, and is there again.
    let (cut, seen) = (two.b.dir.at("cut"), two.b.dir.at("seen"));
    two.b.script(
        &cut,
        &format!(
            "echo x >> '{seen}'; [ $(wc -l < '{seen}') -eq 2 ] && exit 1\nexec git-upload-pack \"$@\""
        ),
    );
    git(&two.b.code, &["config", "remote.origin.uploadpack", &cut]);
    let is_tried = |of: &Fixture| {
        let file = fs::read(of.error_path()).ok();
        RemoteError::is_tried_again(file.as_deref())
    };
    let one = two.sync(&two.b, &[], 2);
    assert_eq!(ends(&one), as_ends("incomplete", "not tried"), "{one:?}");
    assert_eq!(
        (two.b.error(), is_tried(&two.b)),
        (Some("incomplete"), true)
    );
    assert_eq!(two.records_on_remote().len(), 2);
    git(
        &two.b.code,
        &["config", "--unset", "remote.origin.uploadpack"],
    );
    let one = two.sync(&two.b, &[], 0);
    assert_eq!(ends(&one), as_ends("merged", "done"));
    assert_eq!((two.b.error(), is_tried(&two.b)), (None, true));
    // What was refused waits for somebody.
    two.b.did("codex:3", "three", 1, "HEAD");
    two.hook("pre-receive", "exit 1");
    two.sync(&two.b, &[], 2);
    assert!(!is_tried(&two.b));
}
