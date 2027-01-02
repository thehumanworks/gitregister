//! What a remote has changes between the look and the fetch, and the clone holds the state of the look already (DECISIONS D93): what
//! Git brought is what is judged, and nothing of it stays that no ref leads to.

use super::served::*;
use super::world::*;
use crate::disturbed::Fault;
use crate::git;
use crate::plant;
use crate::processes::gits;
use crate::run_on;
use crate::support::put_program;
use crate::sync::{Two, refs, session_name};

/// The objects of the store of the second clone that no ref leads to.
fn unreachable(two: &Two) -> String {
    let store = two.b.store();
    let said = plant::git_with(&store, &["fsck", "--unreachable", "--no-reflogs"], b"");
    assert!(!said.contains("missing"), "{said}");
    said
}

/// Points the ref of the session on the remote to a commit.
fn points(two: &Two, commit: &str) {
    let name = session_name(SESSION);
    git(&two.remote, &["update-ref", &name, commit]);
}

/// The second clone has the first state of the session, as its own or as one of the remote, and knows the entry of the next one,
/// which it lacks. The remote has the ref still at the first. Gives both commits.
fn behind(two: &Two, is_own: bool) -> [String; 2] {
    let old = two.session_on_remote(SESSION).unwrap();
    if is_own {
        let name = session_name(SESSION);
        let refspec = format!("{name}:{name}");
        git(two.b.store(), &["fetch", "-q", &two.a.store(), &refspec]);
    } else {
        prints(two, &two.b, &FETCH);
    }
    let prompt = format!("{MARKER} is what I ask for");
    two.a.did(SESSION, &prompt, 4, "HEAD");
    two.sync(&two.a, &[], 0);
    let new = two.session_on_remote(SESSION).unwrap();
    points(two, &old);
    assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
    assert_eq!(unreachable(two), "");
    [old, new]
}

// REQ-SYNC-006, REQ-SYNC-007, DECISIONS D93: the ref of the session moves before the look, and at each request of the command for the
// lock, the last of which is behind the look. What the look sees is what is judged: the new state is printed and kept, and with the
// look at the old one, which the store has whole, the remote has only that. The next run gives the new one then.
#[test]
fn a_state_that_moves_on_is_not_judged_by_the_look_at_the_old_one() {
    for git_program in gits() {
        for is_own in [false, true] {
            let two = shared(git_program.clone());
            let [old, new] = behind(&two, is_own);
            let saved = two.b.dir.at("saved");
            crate::copy(&two.b.register(), &saved);
            // Without a move there is nothing newer, and that is said.
            let mut machine = two.machine(&two.b);
            let ran = run_on(&FETCH, &mut machine);
            assert_eq!((ran.status, ran.out.as_str()), (2, ""));
            assert!(ran.err.contains("origin: has only an older state."));
            let requests = machine.locked;
            drop(machine);
            assert!(requests >= 1);
            for number in 0..=requests {
                crate::copy(&saved, &two.b.register());
                points(&two, &old);
                let (remote, name, to) = (two.remote.clone(), session_name(SESSION), new.clone());
                let moves = move || {
                    git(&remote, &["update-ref", &name, &to]);
                };
                let mut machine = match number {
                    0 => before_look(&two, &two.b, moves),
                    _ => at_request(&two, &two.b, number, moves),
                };
                let mut ran = run_on(&FETCH, &mut machine);
                drop(machine);
                if number == requests {
                    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
                    assert!(ran.err.contains("origin: has only an older state."));
                    let kept = refs(&two.b.store(), &kept_as("origin", SESSION));
                    assert_eq!(kept[0].1, old, "{number}");
                    assert_eq!(unreachable(&two), "", "{number}, own: {is_own}");
                    ran = two.run(&two.b, &FETCH);
                }
                assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{number}");
                assert_eq!(ran.out, two.a.ok(&READ), "{number}");
                let kept = refs(&two.b.store(), &kept_as("origin", SESSION));
                assert_eq!(kept[0].1, new, "{number}");
                assert_eq!(unreachable(&two), "", "{number}, own: {is_own}");
            }
        }
    }
}

/// Lets the remote have, at each connection, the state that `script` puts into `$to`. It knows the number of the connection as `$n`,
/// and both states as `$old` and `$new`. One try has three: the look, the fetch and the look after it.
fn serves(two: &Two, [old, new]: &[String; 2], script: &str) {
    let program = two.b.dir.at("pack");
    let (remote, name) = (&two.remote, session_name(SESSION));
    let script = format!(
        "#!/bin/sh\necho run >> \"$0.runs\"\nn=$(( $(wc -l < \"$0.runs\") ))\nold={old}\nnew={new}\n{script}\ngit -C '{remote}' update-ref {name} $to\nexec git upload-pack '{remote}'\n"
    );
    put_program(&program, script, 0o755);
    let key = "remote.origin.uploadpack";
    git(&two.b.code, &["config", key, &program]);
}

// REQ-SYNC-006, REQ-NFR-009, DECISIONS D93: a ref that moves after every look at a state that is not here. The command gives up and says so, and leaves nothing
// of what it was sent.
#[test]
fn a_state_that_moves_after_every_look_is_given_up() {
    for is_own in [false, true] {
        let two = plain();
        let states = behind(&two, is_own);
        let before = refs(&two.b.store(), "refs/register/");
        serves(&two, &states, "to=$old; [ $((n % 3)) -ne 1 ] || to=$new");
        let said = says(&two, &two.b, &FETCH);
        let expected = "origin: it was changed by others at each of 5 tries";
        assert!(said.contains(expected), "{said}");
        assert_eq!(refs(&two.b.store(), "refs/register/"), before);
        assert_eq!(unreachable(&two), "");
    }
}

// REQ-SYNC-006, DECISIONS D93: the ref moves for the fetch alone and is back at the look after it. The old state is what the remote
// has. The store has all of it, so nobody is asked again and nothing is sent.
#[test]
fn a_state_that_was_there_for_a_moment_leaves_nothing() {
    for is_own in [false, true] {
        let two = plain();
        let states = behind(&two, is_own);
        serves(&two, &states, "to=$old; [ $((n % 3)) -ne 2 ] || to=$new");
        let said = says(&two, &two.b, &FETCH);
        assert!(said.contains("origin: has only an older state."), "{said}");
        assert_eq!(unreachable(&two), "", "own: {is_own}");
        let runs = std::fs::read_to_string(two.b.dir.at("pack.runs")).unwrap();
        assert_eq!(runs.lines().count(), 1);
    }
}

// REQ-SYNC-005, REQ-SYNC-006, DECISIONS D93: the same for the ledger. A run was killed between its fetch and its ref, so the store has
// that commit of the ledger, and the remote gets the next one after the look of the next run. What that run was sent is what it takes.
#[test]
fn a_ledger_that_moves_on_is_not_taken_as_it_was_before() {
    for command in [&["fetch", "origin"][..], &["sync", "origin"]] {
        let two = plain();
        let ledger = || git(&two.remote, &["rev-parse", "refs/register/ledger"]);
        two.a.did("codex:2", "the second one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        let mut probe = two.machine(&two.b);
        let saved = two.b.dir.at("saved");
        crate::copy(&two.b.register(), &saved);
        assert_eq!(run_on(command, &mut probe).status, 0);
        let is_fetch = |one: &String| one.contains(" fetch ");
        let at = probe.of_git[probe.git.iter().position(is_fetch).unwrap()];
        let requests = probe.locked;
        drop(probe);
        crate::copy(&saved, &two.b.register());
        let mut machine = two.machine(&two.b);
        machine.fault = Some((at, Fault::EndsAfter));
        run_on(command, &mut machine);
        drop(machine);
        crate::copy(&two.b.register(), &saved);
        assert!(unreachable(&two).contains(ledger().trim()));

        let old = ledger();
        two.a.did("codex:3", "the third one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        let new = ledger();
        let points = |to: &str| git(&two.remote, &["update-ref", "refs/register/ledger", to]);
        for number in 1..=requests {
            crate::copy(&saved, &two.b.register());
            points(old.trim());
            let (remote, to) = (two.remote.clone(), new.trim().to_string());
            let mut machine = at_request(&two, &two.b, number, move || {
                git(&remote, &["update-ref", "refs/register/ledger", &to]);
            });
            let ran = run_on(command, &mut machine);
            drop(machine);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{number}");
            let kept = refs(&two.b.store(), "refs/register/remotes/origin/ledger");
            assert_eq!(kept[0].1, new.trim(), "{command:?} {number}");
            assert_eq!(unreachable(&two), "", "{command:?} {number}");
        }
    }
}

/// A remote with the current state and its entry, of which the second clone knows or not.
fn waits(git_program: std::path::PathBuf, protocol: usize, knows: bool) -> Served {
    let served = Served::new(git_program);
    let adds: &[Add] = if knows { &[Add::Entry] } else { &[] };
    served.remote.has(Some(NEW), adds);
    served.fetches();
    served.speaks(protocol);
    served
}

fn adds(add: Add) -> Step {
    Step {
        adds: vec![add],
        ..Step::default()
    }
}

// REQ-SYNC-007, REQ-STORE-007, DECISIONS D93: the tombstone of another session comes with the second look, and its removal takes what
// was just fetched, because no ref leads to it yet. The command fetches it again, and no ref leads to nothing.
// model: OnDemand.RefsLeadToWhatIsThere
#[test]
fn a_tombstone_of_another_session_costs_a_try_and_not_the_transcript() {
    for git_program in gits() {
        for protocol in [0, 2] {
            let served = waits(git_program.clone(), protocol, true);
            let nothing = Step::default;
            let steps = vec![nothing(), nothing(), adds(Add::PurgeOther)];
            let run = served.runs(vec![Add::Entry], steps, None);
            assert_eq!(run.ran.status, 0, "{}", run.ran.err);
            assert_eq!(run.ran.out, served.two.a.ok(&READ));
            assert_eq!(served.kept(), Some(NEW));
            assert!(served.objects(&[NEW]).is_subset(&served.stored()));
            assert_eq!(served.left(), [].into());
            // The look, the fetch, the look and its ledger, and then one more try.
            assert_eq!((run.looks().len(), run.connections, run.packs), (4, 7, 3));
        }
    }
}

// REQ-SYNC-007, REQ-NFR-004, DECISIONS D93: colleagues sync all the time, and the transcript stands still. What was fetched is judged by
// the ledger that came meanwhile, and is not thrown away for it.
// model: OnDemand.AnHonestTranscriptComes
#[test]
fn a_ledger_that_moves_at_every_connection_costs_no_second_download() {
    for git_program in gits() {
        for protocol in [0, 2] {
            let served = waits(git_program.clone(), protocol, true);
            let steps = (0..20).map(|number| adds(Add::Record(number)));
            let run = served.runs(vec![Add::Entry], steps.collect(), None);
            assert_eq!((run.ran.status, run.ran.err.as_str()), (0, ""));
            assert_eq!(run.ran.out, served.two.a.ok(&READ));
            // Two looks, two ledgers and one transcript.
            assert_eq!((run.connections, run.packs), (5, 3));

            // The entry itself comes after the tree.
            let served = waits(git_program.clone(), protocol, false);
            let steps = vec![Step::default(), Step::default(), adds(Add::Entry)];
            let run = served.runs(vec![], steps, None);
            assert_eq!((run.ran.status, run.ran.err.as_str()), (0, ""));
            assert_eq!(run.ran.out, served.two.a.ok(&READ));
            assert_eq!((run.connections, run.packs), (4, 2));
        }
    }
}

// REQ-SYNC-007, DECISIONS D78: the tree has no entry yet, and the ledger still moves: the second look brings somebody else's record.
// Or the store had the tree from a run that was killed, and there was one look only. Neither is a reason to refuse it: the entry is
// on its way, and the next try finds it.
// model: OnDemand.NoHonestTranscriptIsRefused
#[test]
fn a_transcript_without_an_entry_is_not_refused_while_the_ledger_moves() {
    for git_program in gits() {
        for protocol in [0, 2] {
            for is_here in [false, true] {
                let served = waits(git_program.clone(), protocol, false);
                let mut steps = vec![Step::default()];
                if is_here {
                    let name = session_name(SESSION);
                    let by_hand = ["fetch", "-q", "--no-write-fetch-head", &served.two.remote];
                    let store = served.two.b.store();
                    git(store, &[&by_hand[..], &[&name]].concat());
                    assert!(served.objects(&[NEW]).is_subset(&served.stored()));
                } else {
                    // The fetch, the second look and its ledger.
                    let nothing = Step::default;
                    steps.extend([nothing(), adds(Add::Record(1)), nothing()]);
                }
                steps.push(adds(Add::Entry));
                let run = served.runs(vec![], steps, None);
                let told = format!("protocol {protocol}, here: {is_here}");
                assert_eq!(run.ran.status, 0, "{told}: {}", run.ran.err);
                assert_eq!(run.ran.out, served.two.a.ok(&READ), "{told}");
                assert_eq!((served.kept(), served.left()), (Some(NEW), [].into()));
            }
        }
    }
}

// REQ-SYNC-006, REQ-SYNC-007, REQ-NFR-009, DECISIONS D93: a fetch that fails can leave objects, and so can one before a look without an
// answer. Nothing of it stays. With the same commit at the ref this remote is done, and with another one it is tried again.
// model: OnDemand.NothingStaysWithoutARef
#[test]
fn a_fetch_that_fails_leaves_nothing() {
    let goes = |wrong| Step {
        wrong,
        ..Step::default()
    };
    for git_program in gits() {
        for protocol in [0, 2] {
            let served = waits(git_program.clone(), protocol, true);
            let saved = served.saves("saved");
            let runs = |steps| {
                served.restores(&saved);
                served.remote.has(Some(NEW), &[Add::Entry]);
                let run = served.runs(vec![Add::Entry], steps, None);
                assert_eq!((run.ran.status, run.ran.out.as_str()), (2, ""));
                assert_eq!(
                    served.left(),
                    [].into(),
                    "protocol {protocol}: {:?}",
                    run.had
                );
                assert!(!holds(&served.two.b, FALSE));
                run
            };
            for wrong in [
                Wrong::Silent,
                Wrong::Hollow,
                Wrong::Another(FOREIGN),
                Wrong::Another(OLD),
            ] {
                let run = runs(vec![goes(Wrong::Nothing), goes(wrong)]);
                let said = format!(
                    "origin: incomplete: Git could not fetch {}",
                    served.commit(NEW)
                );
                assert!(run.ran.err.contains(&said), "{wrong:?}: {}", run.ran.err);
                assert_eq!((run.connections, served.kept()), (3, None));

                let moved = Step {
                    to: Some(Some(OLD)),
                    ..Step::default()
                };
                let run = runs(vec![goes(Wrong::Nothing), goes(wrong), moved]);
                let said = "origin: has only an older state";
                assert!(run.ran.err.contains(said), "{wrong:?}: {}", run.ran.err);
                assert_eq!((run.connections, served.kept()), (6, Some(OLD)));

                let run = runs(vec![goes(Wrong::Nothing), goes(wrong), goes(Wrong::Silent)]);
                assert!(
                    run.ran.err.contains("origin: unreachable"),
                    "{}",
                    run.ran.err
                );
                assert_eq!(served.kept(), None);
            }
            // All of it came, and the second look has no answer.
            let run = runs(vec![
                goes(Wrong::Nothing),
                goes(Wrong::Nothing),
                goes(Wrong::Silent),
            ]);
            assert!(
                run.ran.err.contains("origin: unreachable"),
                "{}",
                run.ran.err
            );
            assert_eq!((run.connections, run.packs, served.kept()), (3, 1, None));

            // The ledger moved, and another state comes in its place: at the first look, and at the second one.
            for looks in [1, 2] {
                let mut steps = vec![Step::default(); 2 * looks - 2];
                steps.extend([adds(Add::Record(1)), goes(Wrong::Another(FOREIGN))]);
                let run = runs(steps);
                let said = "origin: incomplete: Git could not fetch";
                assert!(run.ran.err.contains(said), "{looks}: {}", run.ran.err);
                // The last one asks what became of the ledger.
                let cost = (run.looks().len(), run.connections);
                assert_eq!((cost, served.kept()), ((looks, 2 * looks + 1), None));
            }
        }
    }
}

// REQ-SYNC-006, REQ-SYNC-007, REQ-PRIV-002. Ledger fetches and the session fetches of sync
// use a ref, so a transient value can arrive beside a commit left by an interrupted run.
// It gets no ref, cannot be read or published through gitregister and goes at the next removal.
// On-demand reads of the session itself have the stronger D93 rule tested above.
#[test]
fn a_ref_that_moves_back_does_not_authorise_what_git_brought_beside_it() {
    for program in gits() {
        for command in [&["fetch", "origin"][..], &["sync", "origin"], &FETCH] {
            moved_back(program.clone(), command, true);
        }
        moved_back(program, &["sync", "origin"], false);
    }
}

fn moved_back(program: std::path::PathBuf, command: &[&str], ledger: bool) {
    use register_kernel::names::LEDGER_REF;
    let served = Served::new(program);
    let two = &served.two;
    let here = &two.b;
    here.ok(&["share", "origin", "all"]);
    let (name, other) = if ledger {
        served.remote.has(Some(NEW), &[Add::Entry]);
        let files = [plant::file("unexpected", FALSE)];
        let other = plant::commit(&two.remote, &files);
        (LEDGER_REF.to_string(), other.as_str().to_string())
    } else {
        here.did(SESSION, "second clone", 5, "HEAD");
        (session_name(SESSION), served.commit(FOREIGN).to_string())
    };
    let before = refs(&two.remote, &name)[0].1.clone();
    // The intended commit is already here, but not under a ref of the remote.
    git(
        here.store(),
        &["fetch", "--no-write-fetch-head", &two.remote, &name],
    );
    assert!(!holds(here, FALSE));
    let (remote, away, back) = (two.remote.clone(), other.clone(), before.clone());
    let mut machine = two.machine(here);
    let mut step = 0;
    machine.before_git = Some(Box::new(move |args| {
        if step == 0 && args.contains(&"fetch") && args.contains(&name.as_str()) {
            plant::point(&remote, &name, &away);
            step = 1;
        } else if step == 1 && args.contains(&"ls-remote") {
            plant::point(&remote, &name, &back);
            step = 2;
        }
    }));
    let ran = run_on(command, &mut machine);
    drop(machine);
    assert_eq!(ran.status, 0, "{command:?} {ledger}: {ran:?}");
    assert!(
        !ran.out.contains(FALSE) && !ran.err.contains(FALSE),
        "{ran:?}"
    );
    if command == FETCH {
        assert!(ran.out.contains(MARKER));
    }
    assert!(holds(here, FALSE), "{command:?} {ledger}");
    assert!(unreachable(two).contains(&other));
    if ledger {
        let kept = refs(&here.store(), "refs/register/remotes/origin/ledger");
        assert_eq!(kept[0].1, before);
    }
    assert!(!here.ok(&["show", "HEAD"]).contains(FALSE));
    two.sync(here, &[], 0);
    let links = git(
        &two.remote,
        &["rev-list", "--objects", "--no-object-names", "--all"],
    );
    assert!(!links.lines().any(|id| id == other));
    let removal = two.run(here, &["purge", SESSION]);
    assert_eq!(removal.status, 0, "{removal:?}");
    assert!(!holds(here, FALSE));
}
