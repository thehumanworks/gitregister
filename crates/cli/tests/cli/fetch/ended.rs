//! A `fetch` that ends anywhere and the next one, one beside another command, and one without a remote to ask.

use std::fs;

use register_core::ids::SnapshotId;

use super::*;
use crate::copy;
use crate::disturbed::Fault;
use crate::install::drained::wait_until;
use crate::make::tombstone;

/// The tree of the ledger, whose commits differ with the time.
fn content(pair: &Pair) -> (String, Vec<Option<Vec<u8>>>, Option<CommitId>) {
    let store = pair.here.store();
    let tree = git(&store, &["rev-parse", &format!("{LEDGER_REF}^{{tree}}")]);
    let sessions = git(&store, &["for-each-ref", "refs/register/sessions"]);
    (tree + &sessions, pair.left().1, pair.kept())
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
    copy(&register, &start);
    let mut machine = Disturbed::new(&pair.here.code);
    let one = pair.fetch_on(&mut machine, 0);
    let calls = machine.calls;
    assert!((40..140).contains(&calls), "{calls}");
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
        assert!(
            [0, 2].contains(&ran.status),
            "{fault:?} at {at}: {}",
            ran.err
        );
        assert_eq!(ran.status == 0, ran.err.is_empty(), "{fault:?} at {at}");
        drop(machine);
        let one = pair.fetch(0);
        assert_eq!(content(&pair), expected, "{fault:?} at {at} of {calls}");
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

// REQ-SYNC-001: the state of a remote is not the only thing that has its name. Where the file system takes two names for one,
// the message does not promise more than is true: with a ledger fetched only the old name helps today.
#[test]
fn a_remote_with_a_ledger_that_got_other_letters_needs_its_old_name() {
    let pair = Pair::new("sha1");
    pair.share(None, &[link(1, 1, 0)]);
    pair.fetch(0);
    let code = &pair.here.code;
    git(
        code,
        &[
            "config",
            "--rename-section",
            "remote.origin",
            "remote.Origin",
        ],
    );
    let states = format!("{}/state/remotes", pair.here.register());
    if !fs::exists(format!("{states}/Origin")).unwrap() {
        pair.here.ok(&["fetch", "Origin"]);
        return;
    }
    for arguments in [["fetch", "Origin"], ["share", "Origin"]] {
        let ran = pair.here.run(&arguments);
        assert_eq!(ran.status, 2);
        let clause = "If something was fetched under that name, neither is enough, because the store has it under that name too: give the remote that name again instead.";
        assert!(ran.err.contains(clause), "{}", ran.err);
    }
    // Neither is enough. Whoever lifts that takes the clause away with it.
    fs::rename(format!("{states}/origin"), format!("{states}/Origin")).unwrap();
    assert_eq!(pair.here.run(&["fetch", "Origin"]).status, 2);
    fs::rename(format!("{states}/Origin"), format!("{states}/origin")).unwrap();
    git(
        code,
        &[
            "config",
            "--rename-section",
            "remote.Origin",
            "remote.origin",
        ],
    );
    pair.fetch(0);
}
