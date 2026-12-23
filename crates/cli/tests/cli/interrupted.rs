//! An `import` that ends at any point, and the next one (REQ-STORE-007).

use std::fs;

use register_kernel::names::{LEDGER_REF, session_ref};

use crate::disturbed::{Disturbed, Fault};
use crate::import::{EXAMPLE, MORE, key, timeless, word};
use crate::{Fixture, git};

fn copy(from: &str, to: &str) {
    let _ = fs::remove_dir_all(to);
    let copied = std::process::Command::new("cp")
        .args(["-R", from, to])
        .status();
    assert!(copied.unwrap().success());
}

/// What a capture leaves: the refs and the state file.
fn left(fixture: &Fixture) -> (String, Option<Vec<u8>>) {
    (fixture.refs(), fs::read(fixture.state_file()).ok())
}

/// Interrupts the import of `after` at every call, and lets the next one follow: it has to leave exactly what one
/// without an interruption leaves.
fn interrupt_everywhere(format: &str, before: Option<&str>, after: &str) {
    let fixture = Fixture::with_store(format);
    let register = fixture.register();
    if let Some(before) = before {
        fixture.imported(before);
    }
    let start = fixture.dir.at("start");
    copy(&register, &start);
    fixture.put(after);
    let mut machine = Disturbed::new(&fixture.code);
    assert_eq!(fixture.import_with(&mut machine).status, 0);
    let calls = machine.calls;
    assert!((15..60).contains(&calls), "{calls}");
    let expected = left(&fixture);

    // What ends before a call has the disk of what ends after the one before it. So only a call with an input can also
    // end within.
    let every = |fault| (1..=calls).map(move |at| (at, fault));
    let within = machine.with_input.iter().map(|at| (*at, Fault::EndsWithin));
    let faults = every(Fault::Fails)
        .chain(every(Fault::EndsAfter))
        .chain(within);
    let mut words = Vec::new();
    for (at, fault) in faults {
        copy(&start, &register);
        let mut machine = Disturbed::new(&fixture.code);
        machine.fault = Some((at, fault));
        let ended = fixture.import_with(&mut machine);
        assert!([0, 2].contains(&ended.status));
        drop(machine);
        let ran = fixture.import();
        assert_eq!(ran.status, 0, "{fault:?} at {at}: {}", ran.err);
        assert_eq!(left(&fixture), expected, "{fault:?} at {at}");
        words.push(word(&ran.out).to_string());
    }
    for word in ["captured", "unchanged"] {
        assert!(words.iter().any(|one| one == word), "never {word}");
    }
}

// REQ-STORE-007
#[test]
fn a_first_import_that_ends_anywhere_is_made_good_by_the_next_one() {
    interrupt_everywhere("sha1", None, EXAMPLE);
}

// REQ-STORE-007
#[test]
fn an_import_that_replaces_and_ends_anywhere_is_made_good_by_the_next_one() {
    let grown = [EXAMPLE, MORE].concat();
    interrupt_everywhere("sha256", Some(EXAMPLE), &grown);
}

// REQ-STORE-007
#[test]
fn an_import_without_times_that_ends_anywhere_is_made_good_by_the_next_one() {
    interrupt_everywhere("sha1", Some(&timeless(1)), &timeless(2));
}

// REQ-STORE-007, DECISIONS D29: a Git that was killed can leave one of the two refs moved and the other not. The state
// is made with plain Git. One import completes it, says so, and adds nothing twice.
#[test]
fn a_transaction_that_was_half_done_is_completed() {
    let session = session_ref(key().id().as_str()).unwrap();
    for format in ["sha1", "sha256"] {
        for (one, two) in [
            (EXAMPLE.to_string(), EXAMPLE.to_string() + MORE),
            (timeless(1), timeless(2)),
        ] {
            // With an earlier capture, and without one.
            for has_earlier in [true, false] {
                let fixture = Fixture::with_store(format);
                let store = fixture.store();
                let point = |name: &str, to: &Option<String>| match to {
                    Some(id) => git(&store, &["update-ref", name, id]),
                    None => git(&store, &["update-ref", "-d", name]),
                };
                let read = |name: &str| {
                    let refs = git(&store, &["for-each-ref", "--format=%(objectname)", name]);
                    refs.lines().next().map(str::to_string)
                };
                if has_earlier {
                    fixture.imported(&one);
                }
                let before = [LEDGER_REF, &session].map(read);
                let state = fs::read(fixture.state_file()).ok();
                fixture.imported(&two);
                let after = [LEDGER_REF, &session].map(read);
                let new_state = fs::read(fixture.state_file()).unwrap();
                let records = git(&store, &["rev-parse", &format!("{LEDGER_REF}^{{tree}}")]);
                let count = fixture.ledger().len();
                assert_eq!(count, if has_earlier { 2 } else { 1 });

                for (moved, expected) in [(0, "completed"), (1, "captured")] {
                    point(LEDGER_REF, &before[0]);
                    point(&session, &before[1]);
                    // Without the ref that did not move, its objects are not needed and may be gone.
                    let name = [LEDGER_REF, &session][moved];
                    point(name, &after[moved]);
                    git(&store, &["reflog", "expire", "--expire=now", "--all"]);
                    git(&store, &["gc", "-q", "--prune=now"]);
                    let other = after[1 - moved].as_deref().unwrap();
                    let is_there = std::process::Command::new("git")
                        .args(["-C", &store, "cat-file", "-e", other])
                        .output();
                    assert!(
                        !is_there.unwrap().status.success(),
                        "the half is really lost"
                    );
                    match &state {
                        Some(state) => fs::write(fixture.state_file(), state).unwrap(),
                        None => fs::remove_file(fixture.state_file()).unwrap(),
                    }

                    // A day later.
                    let mut machine = Disturbed::new(&fixture.code);
                    machine.now += 86_400_000_000_000;
                    let ran = fixture.import_with(&mut machine);
                    assert_eq!((ran.status, word(&ran.out)), (0, expected), "{}", ran.err);
                    assert_eq!(read(&session), after[1]);
                    let tree = git(&store, &["rev-parse", &format!("{LEDGER_REF}^{{tree}}")]);
                    assert_eq!(tree, records);
                    assert_eq!(fixture.ledger().len(), count);
                    assert_eq!(fixture.transcripts(), [two.as_str()]);
                    assert_eq!(fs::read(fixture.state_file()).unwrap(), new_state);
                    assert_eq!(word(&fixture.import().out), "unchanged");
                }
            }
        }
    }
}

// REQ-STORE-007, REQ-CAPTURE-005: imports at the same time, two of the same file and one of another session. Each waits
// for the others, nothing is lost and nothing is recorded twice.
#[test]
fn imports_at_the_same_time_do_not_disturb_each_other() {
    let fixture = Fixture::with_store("sha1");
    fixture.put(EXAMPLE);
    let other = fixture.dir.at("other.jsonl");
    fs::write(&other, EXAMPLE.replace("run_42", "run_43")).unwrap();
    let files = [fixture.transcript(), fixture.transcript(), other];
    let words: Vec<String> = std::thread::scope(|scope| {
        let runs = files.iter().map(|file| {
            let import = || {
                // On a machine that is slow enough the wait for the lock can end, and then the advice is to try again.
                loop {
                    let ran = fixture.run(&["import", file]);
                    if !ran.err.contains("try again") {
                        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
                        return word(&ran.out).to_string();
                    }
                }
            };
            scope.spawn(import)
        });
        let runs: Vec<_> = runs.collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    let mut same = [words[0].as_str(), &words[1]];
    same.sort();
    assert_eq!(
        (same, words[2].as_str()),
        (["captured", "unchanged"], "captured")
    );
    assert_eq!(fixture.ledger().len(), 2);
    assert_eq!(fixture.transcripts(), [EXAMPLE]);
}
