//! A writer that is interrupted at every point (REQ-STORE-007).

use std::fs;
use std::process::Command;

use register_core::ids::CommitId;
use register_core::plan::StorePlan;
use register_host::{Applied, Host, Layout, Limits, Locked, Store};
use register_kernel::redact::Redacted;

use crate::apply::leftovers;
use crate::make::{adding, entry, link, redacted, session, snapshot, void};
use crate::watched::{Fault, Watched};
use crate::{Fixture, host, moves, session_head};

/// Session 1 is replaced, 2 is new and 3 goes away, and two records are added.
fn plan<'a>(
    base: Option<CommitId>,
    old: [Option<CommitId>; 3],
    texts: &'a [Redacted; 2],
) -> StorePlan<'a> {
    let [one, two, three] = [1, 2, 3].map(session);
    let new = snapshot(&one, 5, &texts[0]);
    let mut plan = adding(
        base,
        vec![entry(&new.manifest), link(7, 1, 0), void(1, 1, 0)],
    );
    let [old_one, old_two, old_three] = old;
    plan.replace_session(&one, old_one, vec![new]).unwrap();
    plan.replace_session(&two, old_two, vec![snapshot(&two, 6, &texts[1])])
        .unwrap();
    if let Some(old) = old_three {
        plan.delete_session(&three, old).unwrap();
    }
    plan
}

/// Reads the store and plans, like a command that is started anew.
fn plan_again<'a>(
    host: &mut impl Host,
    layout: &Layout,
    texts: &'a [Redacted; 2],
) -> StorePlan<'a> {
    let base = Store::new(host, layout, Limits::default())
        .ledger_head()
        .unwrap();
    let old = [1, 2, 3].map(|number| session_head(host, layout, &session(number)));
    plan(base, old, texts)
}

fn run(program: &str, args: &[&str]) {
    assert!(Command::new(program).args(args).status().unwrap().success());
}

/// The refs that somebody reads.
fn real_refs(fixture: &Fixture) -> String {
    let refs = fixture.refs();
    let lines = refs
        .lines()
        .filter(|line| !line.starts_with("refs/register/tmp/"));
    lines.map(|line| format!("{line}\n")).collect()
}

/// What the writer finds.
#[derive(Clone, Copy, PartialEq)]
enum Start {
    Clean,
    /// What another writer left that ended after it had made its objects, and what Git leaves when it is killed.
    WithLeftovers,
}

/// Interrupts a writer at each of its calls in each way, and lets a new one follow. `calls` is how many there are.
fn interrupt_everywhere(format: &str, start: Start, calls: usize) {
    let mut fixture = Fixture::new(format);
    let texts = [redacted("new text\n"), redacted("other text\n")];
    let old_text = redacted("old text\n");
    let mut before = adding(None, vec![link(1, 1, 0)]);
    for number in [1, 3] {
        let of = session(number);
        before
            .replace_session(&of, None, vec![snapshot(&of, 1, &old_text)])
            .unwrap();
    }
    moves(fixture.apply(&before));
    // With all objects in one pack there are few directories to look through.
    fixture.git(&["repack", "-a", "-d", "-q"]);
    let refs_before = real_refs(&fixture);
    let (layout, code) = (fixture.layout.clone(), fixture.code.clone());
    let store = layout.store();
    let first_plan = plan_again(&mut fixture.host, &layout, &texts);
    let apply = |fault, plan: &StorePlan<'_>| {
        let mut watched = Watched::new(host(&code));
        watched.fault = fault;
        let applied = watched.apply(&layout, plan, Locked::Held);
        (applied, watched)
    };
    if start == Start::WithLeftovers {
        // It ends after the call that makes the objects. No call before that one changes anything.
        let mut at = 0;
        while !fixture.refs().contains("refs/register/tmp/") {
            at += 1;
            let (ended, _) = apply(Some((at, Fault::EndsAfter)), &first_plan);
            assert!(ended.is_err());
        }
        assert_eq!(fixture.refs().matches("refs/register/tmp/").count(), 3);
        fixture.git(&["repack", "-a", "-d", "-q"]);
        fs::create_dir_all(format!("{store}/objects/ab")).unwrap();
        for name in [
            "fast_import_crash_7",
            "objects/pack/tmp_pack_x",
            "objects/pack/pack-x.keep",
            "objects/ab/tmp_obj_x",
            "refs/register/ledger.lock",
            "packed-refs.lock",
            "packed-refs.new",
        ] {
            fs::write(format!("{store}/{name}"), "fast-import").unwrap();
        }
    }
    let saved = fixture.dir.path().join("saved");
    let saved = saved.to_str().unwrap();
    run("cp", &["-R", &store, saved]);
    let restore = || {
        run("rm", &["-rf", &store]);
        run("cp", &["-R", saved, &store]);
    };

    // Without an interruption.
    let (undisturbed, watched) = apply(None, &first_plan);
    moves(undisturbed);
    assert_eq!(watched.calls, calls, "{:#?}", watched.log);
    let refs_after = fixture.refs();
    assert_ne!(refs_after, refs_before);

    let mut both = [false, false];
    for (kind, fault) in [Fault::Fails, Fault::EndsWithin, Fault::EndsAfter]
        .into_iter()
        .enumerate()
    {
        for at in 1..=calls {
            // The next writer has the same plan, or reads the store and plans again. While tidying up that makes no
            // difference, so there the two take turns.
            for replans in [false, true] {
                if start == Start::WithLeftovers && replans != ((kind + at) % 2 == 0) {
                    continue;
                }
                let name = format!("{format} {fault:?} at {at}, replans: {replans}");
                restore();
                let (interrupted, watched) = apply(Some((at, fault)), &first_plan);
                assert!(watched.calls >= at, "{name}: the fault did not come");
                // Every call after the end of the process fails, so only tidying up can fail without an error.
                assert!(interrupted.is_err() || fault == Fault::Fails, "{name}");
                assert_ne!(interrupted, Ok(Applied::Moved), "{name}");
                // All of the refs, or none of them.
                let refs = real_refs(&fixture);
                assert!(refs == refs_before || refs == refs_after, "{name}");
                assert!(interrupted.is_err() || refs == refs_after, "{name}");
                both[usize::from(refs == refs_after)] = true;

                let next_plan = match replans {
                    true => plan_again(&mut host(&code), &layout, &texts),
                    false => first_plan.clone(),
                };
                moves(apply(None, &next_plan).0);
                assert_eq!(fixture.refs(), refs_after, "{name}");
                assert_eq!(leftovers(&fixture), [""; 0], "{name}");
            }
            fixture.git(&["fsck", "--strict"]);
        }
    }
    assert_eq!(both, [true, true]);
}

// REQ-STORE-007: seven listings for tidying up (the store, the register's refs, those of sessions and two directories in
// it, the packs, the objects), and five commands: reading the refs, looking for the records, making the objects, checking
// the new ledger, moving the refs.
#[test]
fn an_interruption_at_any_call_loses_nothing_and_repeats_nothing() {
    interrupt_everywhere("sha1", Start::Clean, 12);
}

// REQ-STORE-007
#[test]
fn an_interruption_at_any_call_loses_nothing_in_a_sha256_repository() {
    interrupt_everywhere("sha256", Start::Clean, 12);
}

// REQ-STORE-007: also while what an earlier interruption left is taken away. Beside the calls above that takes three more
// listings, reading one `.keep` file, removing seven files, deleting the refs and removing their directory.
#[test]
fn an_interruption_while_tidying_up_loses_nothing() {
    interrupt_everywhere("sha1", Start::WithLeftovers, 25);
}
