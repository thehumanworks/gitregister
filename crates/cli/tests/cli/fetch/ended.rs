//! A `fetch` that ends anywhere and the next one, one beside another command, and one without a remote to ask.

use std::fs;

use register_core::ids::SnapshotId;

use super::*;
use crate::copy;
use crate::disturbed::Fault;
use crate::install::drained::wait_until;
use crate::make::{session, tombstone};
use crate::processes::{Counted, gits};

/// The tree of the ledger, whose commits differ with the time.
fn content(pair: &Pair) -> (String, Vec<Option<Vec<u8>>>, Option<CommitId>) {
    let store = pair.here.store();
    let tree = git(&store, &["rev-parse", &format!("{LEDGER_REF}^{{tree}}")]);
    let sessions = git(&store, &["for-each-ref", "refs/register/sessions"]);
    (tree + &sessions, pair.left().1, pair.kept())
}

/// Count only the two extra walks required by D102 point 6 and M4-8 point 2b. The original
/// bound still covers the walks before writing each ledger, the removal and all other calls.
fn additional_checks(machine: &Disturbed, register: &str, start: &str, is_first: bool) -> usize {
    let commands = |word: &str| {
        machine
            .git
            .iter()
            .enumerate()
            .filter(|(_, command)| command.contains(word))
            .map(|(i, _)| i)
            .collect::<Vec<_>>()
    };
    let once = |word: &str| {
        let found = commands(word);
        assert_eq!(found.len(), 1, "{word}: {found:?}");
        found[0]
    };
    let fetch = once(" fetch ");
    let import = once(" fast-import ");
    let prune = once(" gc ");
    let asked = once("--batch-all-objects");
    let updates = commands(" update-ref ");
    assert_eq!(updates.len(), 3);
    assert!(fetch < updates[0] && updates[0] < import && import < updates[1]);
    assert!(updates[2] < prune && prune < asked);
    assert!(machine.git[prune].contains("--prune=now"));
    assert_eq!(commands(" ls-remote ").len(), 2);

    // Before Git fetches, look in each directory once, including the loose objects' actual
    // two-digit directories. The last call of the walk asks Git about temporary refs.
    let store = format!("{register}/store.git");
    let refs = format!("{store}/refs/register");
    let objects = format!("{store}/objects");
    let packs = format!("{objects}/pack");
    let root = [store.clone(), refs.clone(), packs, objects.clone()];
    let mut before = root.to_vec();
    before.push(format!("{refs}/sessions"));
    before.push(format!(
        "{refs}/sessions/{}",
        &session(1).id().as_str()[..2]
    ));
    if !is_first {
        before.push(format!("{refs}/remotes"));
        before.push(format!("{refs}/remotes/origin"));
    }
    for entry in fs::read_dir(format!("{start}/store.git/objects")).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if name.len() == 2 && name.bytes().all(|b| b.is_ascii_hexdigit()) {
            before.push(format!("{objects}/{name}"));
        }
    }
    before.push(format!("{register}/signing"));
    let listed = &machine.listed;
    let first = listed.iter().position(|path| path == &store).unwrap();
    let mut seen = listed[first..first + before.len()].to_vec();
    seen.sort();
    before.sort();
    assert_eq!(seen, before);
    assert!(machine.git[fetch - 1].ends_with(" refs/register/tmp"));
    let extra = before.len() + 1;
    assert_eq!(machine.of_git[fetch] - machine.of_git[fetch - 2] - 1, extra);

    // After gc, Git's object list alone cannot reveal a crash report or an unfinished pack.
    let last = listed.iter().rposition(|path| path == &store).unwrap();
    assert_eq!(listed[last..last + root.len()], root);
    // After the listings, D112 retires the session's marker, then updates the purge file.
    // Both writes are included in the fault sweep and in the original overall call bound.
    assert_eq!(
        machine.of_git[asked + 1] - machine.of_git[asked] - 1,
        root.len() + 2
    );
    extra + root.len()
}

// REQ-SYNC-006, REQ-STORE-007: whatever call is the last one of a run, also those between the refs, `trusted` and the
// setting, the next run leaves what one without an interruption leaves.
fn interrupt_everywhere(is_first: bool, fault: Fault, words: [&str; 2]) {
    let pair = Pair::new("sha1");
    // A session here, which what arrives purges.
    let transcript = crate::recorded::transcript("codex:1", "x", 1);
    pair.here.imported(&transcript);
    pair.here.add(vec![link(7, 1, 0)]);
    let first = pair.share(None, &[link(1, 1, 0)]);
    if !is_first {
        pair.fetch(0);
    }
    // Something that was not done is remembered, and is over then.
    fs::create_dir_all(format!("{}/state/remotes/origin", pair.here.register())).unwrap();
    fs::write(pair.error_path(), "x").unwrap();
    // Git runs without an end when its input stops inside the line with the second parent. So there are enough records for
    // the half of the input to be among them.
    let mut records = vec![link(1, 1, 0), tombstone(1, None)];
    records.extend((10..20).map(|number| link(number, 1, 0)));
    pair.share(Some(&first), &records);

    let register = pair.here.register();
    let config = format!("{}/.git/config", pair.here.code);
    let (start, old_config) = (pair.here.dir.at("start"), fs::read(&config).unwrap());
    let marker = format!("{register}/state/drafts/{}", session(1).id().as_str());
    crate::write(&marker, b"");
    copy(&register, &start);
    let mut machine = Disturbed::new(&pair.here.code);
    let one = pair.fetch_on(&mut machine, 0);
    let calls = machine.calls;
    let extra = additional_checks(&machine, &register, &start, is_first);
    assert!(!fs::exists(&marker).unwrap());
    assert!(
        (40..280).contains(&(calls - extra)),
        "{calls} including {extra} additional checks"
    );
    // What ends before a call has the disk of what ends after the one before it. So only a call with an input can also
    // end within.
    let every = (1..=calls).map(|at| (at, fault));
    let within = machine.with_input.iter().map(|at| (*at, Fault::EndsWithin));
    let within = within.filter(|_| fault == Fault::EndsAfter);
    let faults: Vec<(usize, Fault)> = every.chain(within).collect();
    let links = if is_first { 11 } else { 10 };
    assert_eq!(arrived(&one), [links, 0, 0, 1, 0, 1, 0]);
    let expected = content(&pair);
    assert!(expected.1[0].is_some() && expected.1[1].is_none());
    drop(machine);

    let mut said = Vec::new();
    for (at, fault) in faults {
        copy(&start, &register);
        fs::write(&config, &old_config).unwrap();
        let mut machine = Disturbed::new(&pair.here.code);
        machine.fault = Some((at, fault));
        let ran = run_on(&["fetch", "origin"], &mut machine);
        assert!(machine.calls >= at, "never reached {fault:?} at {at}");
        if fault == Fault::EndsWithin {
            assert!(machine.with_input.contains(&at), "no input at {at}");
        }
        assert!(
            [0, 2].contains(&ran.status),
            "{fault:?} at {at}: {}",
            ran.err
        );
        assert_eq!(ran.status == 0, ran.err.is_empty(), "{fault:?} at {at}");
        drop(machine);
        let one = pair.fetch(0);
        assert_eq!(content(&pair), expected, "{fault:?} at {at} of {calls}");
        assert!(
            !fs::exists(&marker).unwrap(),
            "{fault:?} at {at} of {calls}"
        );
        assert!(is_enabled(&pair), "{fault:?} at {at}");
        said.push(text(&one, "fetched"));
    }
    for word in words {
        assert!(said.iter().any(|one| one == word), "never {word}");
    }
}

// REQ-SYNC-006, REQ-STORE-007
#[test]
fn a_first_fetch_that_ends_anywhere_is_completed_by_the_next_one() {
    interrupt_everywhere(true, Fault::EndsAfter, ["merged", "unchanged"]);
}

// REQ-SYNC-006, REQ-STORE-007
#[test]
fn a_later_fetch_that_ends_anywhere_is_completed_by_the_next_one() {
    interrupt_everywhere(false, Fault::EndsAfter, ["merged", "unchanged"]);
}

// REQ-SYNC-006, REQ-STORE-007
#[test]
fn a_fetch_in_which_one_call_fails_is_completed_by_the_next_one() {
    interrupt_everywhere(false, Fault::Fails, ["merged", "unchanged"]);
}

// REQ-SYNC-006: the three gaps of step 4 one by one, made with plain Git: only the ref of the remote moved, the merge is
// there too, and everything but the last file.
#[test]
fn each_gap_of_a_merge_is_closed() {
    let pair = Pair::new("sha1");
    let first = pair.share(None, &[link(1, 1, 0)]);
    pair.fetch(0);
    let old = (
        fs::read(pair.trusted_path()).unwrap(),
        git(pair.here.store(), &["rev-parse", LEDGER_REF]),
    );
    let second = pair.share(Some(&first), &[link(1, 1, 0), link(2, 1, 0)]);
    pair.fetch(0);
    let expected = (pair.records().len(), pair.kept(), pair.trusted());
    assert_eq!(expected, (2, Some(second.clone()), Some(second.clone())));

    // After the ref.
    fs::write(pair.trusted_path(), &old.0).unwrap();
    plant::point(&pair.here.store(), LEDGER_REF, old.1.trim());
    let one = pair.fetch(0);
    assert_eq!(
        (text(&one, "fetched"), arrived(&one)),
        ("merged".into(), [1, 0, 0, 0, 0, 0, 0])
    );
    assert_eq!(
        (pair.records().len(), pair.kept(), pair.trusted()),
        expected
    );
    // The same with a note that is newer than the merge.
    plant::point(&pair.here.store(), LEDGER_REF, old.1.trim());
    assert_eq!(text(&pair.fetch(0), "fetched"), "merged");
    assert_eq!(
        (pair.records().len(), pair.kept(), pair.trusted()),
        expected
    );
    // After the merge.
    fs::write(pair.trusted_path(), &old.0).unwrap();
    assert_eq!(text(&pair.fetch(0), "fetched"), "merged");
    assert_eq!(
        (pair.records().len(), pair.kept(), pair.trusted()),
        expected
    );
    // After `trusted`, with the ref lost.
    git(pair.here.store(), &["update-ref", "-d", KEPT]);
    assert_eq!(text(&pair.fetch(0), "fetched"), "unchanged");
    assert_eq!(
        (pair.records().len(), pair.kept(), pair.trusted()),
        expected
    );
}

// REQ-SYNC-006, REQ-STORE-006: somebody else has the lock, and the command gives up without a change.
#[test]
fn a_store_that_is_locked_is_busy() {
    let pair = Pair::new("sha1");
    let first = pair.share(None, &[link(1, 1, 0)]);
    pair.fetch(0);
    pair.share(Some(&first), &[link(1, 1, 0), link(2, 1, 0)]);
    let before = pair.left();
    let mut machine = Disturbed::new(&pair.here.code);
    machine.busy = usize::MAX;
    let one = pair.fetch_on(&mut machine, 2);
    assert_eq!(text(&one, "fetched"), "busy");
    assert!(
        !machine
            .git
            .iter()
            .any(|command| command.contains(" fetch "))
    );
    assert_eq!(pair.left(), before);
    // It is waited for.
    let mut machine = Disturbed::new(&pair.here.code);
    machine.busy = 3;
    assert_eq!(text(&pair.fetch_on(&mut machine, 0), "fetched"), "merged");
}

// REQ-SYNC-006: the lock is not held while the remote is asked, and is given back whatever happens.
#[test]
fn the_lock_is_held_for_writing_only() {
    let pair = Pair::new("sha1");
    pair.share(None, &[link(1, 1, 0)]);
    for fetches in [1, 0] {
        let mut machine = Disturbed::new(&pair.here.code);
        pair.fetch_on(&mut machine, 0);
        let at = |word: &str| -> Vec<usize> {
            let commands = machine.git.iter().enumerate();
            let found = commands.filter(|(_, command)| command.contains(word));
            found.map(|(at, _)| at).collect()
        };
        let (looks, fetched) = (at("ls-remote"), at(" fetch "));
        // A program that another test starts can have a copy of the lock for a moment. The command asks again then, and runs
        // no Git in between.
        machine.git_before_lock.dedup();
        let [locked] = machine.git_before_lock[..] else {
            panic!("{:?}", machine.git_before_lock);
        };
        // The look is over when the lock is asked for, and everything that writes comes after it.
        assert_eq!((looks.len(), fetched.len()), (1, fetches));
        assert!(looks[0] < locked, "{looks:?} {locked}");
        assert!(fetched.iter().all(|at| *at >= locked), "{fetched:?}");
        assert!(at("fast-import").iter().all(|at| *at >= locked));
        // Another one gets it while this one is still there, as soon as no such copy is left.
        let lock = pair.here.layout().lock();
        wait_until("the lock", || {
            let mut other = crate::real(&pair.here.code);
            register_host::Host::try_lock(&mut other, &lock) == Ok(register_host::Locked::Held)
        });
        drop(machine);
    }
}

// REQ-SYNC-005, REQ-SYNC-006: nobody answers. That passes by itself, so nothing is remembered, and what was remembered
// stays.
#[test]
fn a_remote_that_is_away_is_unreachable() {
    let pair = Pair::new("sha1");
    let away = pair.here.dir.at("away.git");
    fs::rename(&pair.remote, &away).unwrap();
    let one = pair.fetch(2);
    assert_eq!(text(&one, "fetched"), "unreachable");
    assert!(one.get("ledger").is_none());
    assert_eq!(
        (pair.error(), pair.trusted(), is_enabled(&pair)),
        (None, None, false)
    );
    let ran = pair.here.run(&["fetch", "origin"]);
    assert!(
        ran.out.starts_with("origin  unreachable\n  Git: fatal: "),
        "{}",
        ran.out
    );
    fs::create_dir_all(format!("{}/state/remotes/origin", pair.here.register())).unwrap();
    fs::write(pair.error_path(), "what was before").unwrap();
    assert_eq!(text(&pair.fetch(2), "fetched"), "unreachable");
    assert_eq!(fs::read(pair.error_path()).unwrap(), b"what was before");
    fs::rename(&away, &pair.remote).unwrap();
    pair.share(None, &[link(1, 1, 0)]);
    assert_eq!(text(&pair.fetch(0), "fetched"), "merged");
}

// REQ-LEDGER-005: another `fetch` accepts something newer between the look and the lock of this one. The older commit that
// was seen is no history that went back.
#[test]
fn a_look_that_is_too_old_is_made_again() {
    let pair = Pair::new("sha1");
    let first = pair.share(None, &[link(1, 1, 0)]);
    pair.fetch(0);
    let (remote, code) = (pair.remote.clone(), pair.here.code.clone());
    let mut is_done = false;
    let mut machine = Disturbed::new(&pair.here.code);
    machine.before_lock = Some(Box::new(move || {
        if !std::mem::replace(&mut is_done, true) {
            let all = files(&[link(1, 1, 0), link(2, 1, 0)]);
            let id = plant::commit_at(&remote, 1, "records\n", Some(&first), &all);
            plant::point(&remote, LEDGER_REF, id.as_str());
            let ran = run_on(&["fetch"], &mut Disturbed::new(&code));
            assert_eq!(ran.status, 0, "{}", ran.err);
        }
    }));
    let one = pair.fetch_on(&mut machine, 0);
    assert_eq!(text(&one, "fetched"), "unchanged");
    assert_eq!((pair.records().len(), pair.error()), (2, None));
}

// REQ-LEDGER-005: a remote whose history is replaced before every look and again before the fetch ends the run after some
// tries.
#[test]
fn a_remote_that_never_stands_still_is_given_up() {
    let pair = Pair::new("sha1");
    pair.share(None, &[link(1, 1, 0)]);
    let remote = pair.remote.clone();
    let mut number = 1;
    let mut machine = Disturbed::new(&pair.here.code);
    // `trusted` is read before the look and with the lock.
    machine.after_read = Some(Box::new(move |path| {
        if path.ends_with("/trusted") {
            number += 1;
            let id = plant::commit(&remote, &files(&[link(number, 1, 0)]));
            plant::point(&remote, LEDGER_REF, id.as_str());
        }
    }));
    let one = pair.fetch_on(&mut machine, 2);
    let looks = machine
        .git
        .iter()
        .filter(|command| command.contains("ls-remote"));
    // One of the command for each try, and one of the transport after each fetch that came too late.
    assert_eq!(looks.count(), 10);
    assert_eq!(text(&one, "fetched"), "incomplete");
    assert!(text(&one, "error").contains("at each of 5 tries"));
    assert_eq!(
        (pair.kept(), pair.trusted(), pair.error()),
        (None, None, None)
    );
}

// REQ-SYNC-006, REQ-PRIV-003: the ref of a session goes with its only snapshot.
#[test]
fn a_session_without_a_snapshot_is_removed() {
    let pair = Pair::new("sha1");
    let text_of = crate::recorded::transcript("codex:1", "x", 1);
    pair.here.imported(&text_of);
    let snapshots: Vec<SnapshotId> = pair.here.snapshots("codex:1");
    pair.share(None, &[tombstone(1, Some(snapshots[0].clone()))]);
    let one = pair.fetch(0);
    assert_eq!(arrived(&one), [0, 0, 0, 1, 0, 1, 0]);
    assert_eq!(
        git(
            pair.here.store(),
            &["for-each-ref", "refs/register/sessions"]
        ),
        ""
    );
}

// REQ-SYNC-001, REQ-SYNC-006: a remote whose name got other letters, where the file system takes the two names for one. Each
// of the two things that the message says to do is enough, also after a fetch: what the store has goes with the directory.
#[test]
fn a_remote_that_got_other_letters_works_again_as_the_message_says() {
    for git_path in gits() {
        for renames in [true, false] {
            let pair = Pair::new("sha1");
            let first = pair.share(None, &[link(1, 1, 0)]);
            pair.fetch(0);
            // As if a session of the remote had been seen too.
            let of = session(1).id().as_str().to_string();
            let below = format!("sessions/{}/{of}", &of[..2]);
            let kept = |remote: &str| format!("refs/register/remotes/{remote}/{below}");
            plant::point(&pair.here.store(), &kept("origin"), first.as_str());
            let section = [
                "config",
                "--rename-section",
                "remote.origin",
                "remote.Origin",
            ];
            git(&pair.here.code, &section);
            let states = format!("{}/state/remotes", pair.here.register());
            let run =
                |arguments: &[&str]| run_on(arguments, Counted::new(&pair.here, &git_path).host());
            if !fs::exists(format!("{states}/Origin")).unwrap() {
                assert_eq!(run(&["fetch", "Origin"]).status, 0);
                return;
            }
            let before = pair.here.everything();
            for arguments in [["fetch", "Origin"], ["share", "Origin"]] {
                let ran = run(&arguments);
                assert_eq!(ran.status, 2);
                let advice = "Rename the directory to 'Origin' when it is the same remote, or remove it when it is not, then run the command again: what the store has under that name goes with it.";
                assert!(ran.err.contains(advice), "{}", ran.err);
                assert!(
                    !ran.err.contains("give the remote that name"),
                    "{}",
                    ran.err
                );
            }
            assert_eq!(pair.here.everything(), before);

            let old = format!("{states}/origin");
            match renames {
                true => fs::rename(&old, format!("{states}/Origin")).unwrap(),
                false => fs::remove_dir_all(&old).unwrap(),
            }
            let ran = run(&["fetch", "Origin"]);
            assert_eq!(ran.status, 0, "{}", ran.err);
            // The same remote goes on where it was; another one begins.
            let expected = if renames {
                "Origin  unchanged"
            } else {
                "Origin  merged"
            };
            assert!(ran.out.starts_with(expected), "{}", ran.out);
            let names = [
                "for-each-ref",
                "--format=%(refname)",
                "refs/register/remotes",
            ];
            let ledger = "refs/register/remotes/Origin/ledger\n".to_string();
            let sessions = if renames {
                format!("{}\n", kept("Origin"))
            } else {
                String::new()
            };
            assert_eq!(git(pair.here.store(), &names), ledger + &sessions);
            // The history is still followed.
            let next = pair.share(Some(&first), &[link(1, 1, 0), link(2, 1, 0)]);
            let ran = run(&["fetch", "Origin"]);
            assert!(
                ran.out.starts_with("Origin  merged"),
                "{}{}",
                ran.out,
                ran.err
            );
            assert!(git(pair.here.store(), &["for-each-ref"]).contains(next.as_str()));
        }
    }
}

// REQ-SYNC-006, REQ-NFR-006: the refs of two remotes whose names differ only in their letters are two where the file system
// has both, and a removal between the two transactions of a move is healed by the next fetch.
#[test]
fn a_move_that_was_interrupted_is_completed() {
    let states_of = |pair: &Pair| format!("{}/state/remotes", pair.here.register());
    let prepared = || {
        let pair = Pair::new("sha1");
        pair.share(None, &[link(1, 1, 0)]);
        pair.fetch(0);
        let section = [
            "config",
            "--rename-section",
            "remote.origin",
            "remote.Origin",
        ];
        git(&pair.here.code, &section);
        let states = states_of(&pair);
        let _ = fs::rename(format!("{states}/origin"), format!("{states}/Origin"));
        pair
    };
    let pair = prepared();
    let mut whole = Disturbed::new(&pair.here.code);
    assert_eq!(run_on(&["fetch", "Origin"], &mut whole).status, 0);
    let expected = git(pair.here.store(), &["for-each-ref"]);
    for at in 1..=whole.calls {
        let pair = prepared();
        let mut machine = Disturbed::new(&pair.here.code);
        machine.fault = Some((at, Fault::EndsAfter));
        run_on(&["fetch", "Origin"], &mut machine);
        drop(machine);
        let again = run_on(&["fetch", "Origin"], &mut Disturbed::new(&pair.here.code));
        assert_eq!(again.status, 0, "{at}: {}", again.err);
        assert_eq!(git(pair.here.store(), &["for-each-ref"]), expected, "{at}");
    }
}
