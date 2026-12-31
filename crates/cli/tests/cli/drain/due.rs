//! The note that bounds the work of a detached drain (D102).
//! All Git operations are real, except for the stated sizes where a test
//! needs to cross a limit without a large store.
use super::{CLAUDE, CLAUDE_ID, another_prompt, claude};
use crate::disturbed::Disturbed;
use crate::processes::{Counted, gits};
use crate::{Fixture, git, write};
use register_core::drain::{Packed, Parsed};
use register_host::Output;
use std::fs;
use std::path::Path;

fn answer(text: &str) -> Output {
    Output {
        status: 0,
        stdout: text.as_bytes().to_vec(),
        stderr: vec![],
    }
}

pub(crate) fn weighs(kib: u64) -> Output {
    answer(&format!(
        "count: 1\nsize: {}\nin-pack: 0\npacks: 0\nsize-pack: 0\nprune-packable: 0\ngarbage: 0\nsize-garbage: 0\n",
        kib - 12
    ))
}

pub(crate) fn due(machine: &mut Disturbed) {
    machine.counts = vec![weighs(102401)];
}

fn path(fixture: &Fixture) -> String {
    format!("{}/state/packed", fixture.register())
}
fn note(fixture: &Fixture) -> u64 {
    let bytes = fs::read(path(fixture)).unwrap();
    let Parsed::Known(packed) = Packed::parse(&bytes).unwrap() else {
        panic!("a newer note")
    };
    packed.kib()
}
fn packs(machine: &Disturbed) -> usize {
    machine
        .git
        .iter()
        .filter(|command| command.contains(" gc "))
        .count()
}
fn weight_changes(fixture: &Fixture, program: &Path, before: u64, after: u64) -> Disturbed {
    let mut machine = Disturbed::on(Counted::new(fixture, program).host());
    machine.counts = vec![weighs(before), weighs(before), weighs(after)];
    machine
}
fn capture(fixture: &Fixture, number: u64, machine: &mut Disturbed) {
    // Append complete lines. Rewriting the last prompt makes the session diverge (§5.3).
    let mut text = CLAUDE.to_string();
    for turn in 1..=number {
        text.push_str(&another_prompt(&format!("More {turn}.")));
    }
    let transcript = fixture.place("p/s.jsonl", &text);
    let session = claude(CLAUDE_ID);
    fixture.stop(number, &session, &transcript);
    fixture.drain_with(machine);
    assert!(fixture.queued().is_empty(), "{:?}", fixture.logged());
    assert_eq!(fixture.stored(&session), [text]);
}

// REQ-CAPTURE-008, REQ-NFR-004. Either the single file or a pack made by
// fast-import with a hundred objects can account for almost all the weight.
// model: Due.AStoreThatGrowsIsPacked
#[test]
fn a_session_that_grows_is_packed_by_its_size() {
    for program in gits() {
        for first in [
            "count: 8\npacks: 0\nsize: 103424\nsize-pack: 0\n",
            "count: 1\npacks: 1\nin-pack: 100\nsize: 4\nsize-pack: 103424\n",
        ] {
            let fixture = Fixture::with_store("sha1");
            let mut machine = Disturbed::on(Counted::new(&fixture, &program).host());
            machine.counts = vec![answer(first), answer(first), weighs(2560)];
            let file = path(&fixture);
            let pre = first.to_string();
            machine.before_git = Some(Box::new(move |args| {
                if args.contains(&"gc") {
                    assert!(!args.contains(&"--auto"));
                    let expected = if pre.contains("in-pack") {
                        105488
                    } else {
                        103520
                    };
                    let bytes = fs::read(&file).unwrap();
                    assert_eq!(
                        Packed::parse(&bytes),
                        Ok(Parsed::Known(Packed::weigh(expected, 0, 0, 0)))
                    );
                }
            }));
            capture(&fixture, 1, &mut machine);
            assert_eq!(
                (packs(&machine), note(&fixture)),
                (1, 2560),
                "{:?}",
                fixture.logged()
            );
            assert!(fixture.log().is_empty());
        }
    }
}

// REQ-CAPTURE-008, REQ-NFR-004. With an object missing, each further 100 MiB
// gets one try. Neither failure nor the next small capture causes an extra gc.
// model: Due.NothingIsPackedForNothing
#[test]
fn a_gc_that_fails_is_not_tried_after_the_next_answer() {
    for program in gits() {
        let fixture = Fixture::with_store("sha1");
        let id = crate::plant::object(&fixture.store(), "blob", b"missing");
        crate::plant::point(&fixture.store(), "refs/mine", &id);
        fs::remove_file(format!(
            "{}/objects/{}/{}",
            fixture.store(),
            &id[..2],
            &id[2..]
        ))
        .unwrap();
        for (n, kib, tries, lines) in [
            (1, 102401, 1, 1),
            (2, 102402, 0, 1),
            (3, 204801, 0, 1),
            (4, 204802, 1, 2),
        ] {
            let mut machine = weight_changes(&fixture, &program, kib, kib);
            capture(&fixture, n, &mut machine);
            assert_eq!(packs(&machine), tries, "{n}: {:?}", machine.git);
            assert_eq!(
                fixture
                    .logged()
                    .iter()
                    .filter(|line| line.contains("drain-pack"))
                    .count(),
                lines,
                "{n} {:?}",
                fixture.logged()
            );
        }
    }
}

// REQ-NFR-004, D102. The old Git can leave more than the threshold loose,
// or bring it out of a pack of the newer one. The second note counts either.
// model: Due.NothingIsPackedForNothing, Due.AsMuchAgainMakesItDue
#[test]
fn what_a_packing_leaves_does_not_make_the_store_due() {
    for program in gits() {
        for after in [153600, 400000] {
            let fixture = Fixture::with_store("sha1");
            let mut machine = weight_changes(&fixture, &program, 250000, after);
            capture(&fixture, 1, &mut machine);
            assert_eq!((packs(&machine), note(&fixture)), (1, after));
            let mut machine = weight_changes(&fixture, &program, after + 1, after + 1);
            capture(&fixture, 2, &mut machine);
            assert_eq!((packs(&machine), note(&fixture)), (0, after));
        }
    }
}

// REQ-NFR-004. Only a drain writes the note. Repair can make the store lighter.
// model: Due.AsMuchAgainMakesItDue
#[test]
fn what_comes_after_a_repair_counts() {
    for program in gits() {
        let fixture = Fixture::with_store("sha1");
        fixture.imported(crate::import::EXAMPLE);
        let old = Packed::weigh(1_000_000, 0, 0, 0).encode().unwrap();
        write(&path(&fixture), &old);
        let ran = crate::run_on(&["repair"], Counted::new(&fixture, &program).host());
        assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
        assert_eq!(note(&fixture), 1_000_000);
        let mut machine = weight_changes(&fixture, &program, 1024, 1024);
        capture(&fixture, 1, &mut machine);
        assert_eq!((packs(&machine), note(&fixture)), (0, 1024));
        let mut machine = weight_changes(&fixture, &program, 1024 + 102401, 3000);
        capture(&fixture, 2, &mut machine);
        assert_eq!((packs(&machine), note(&fixture)), (1, 3000));
    }
}

// REQ-CAPTURE-008. A failure to write the first note stops every later step.
// model: Due.NothingIsPackedForNothing
#[test]
fn nothing_is_packed_when_the_note_cannot_be_written() {
    for program in gits() {
        let fixture = Fixture::with_store("sha1");
        git(fixture.store(), &["config", "--unset-all", "gc.auto"]);
        let config = format!("{}/config", fixture.store());
        let before = fs::read(&config).unwrap();
        let mut machine = weight_changes(&fixture, &program, 102401, 1024);
        machine.unwritten = Some("/state/packed");
        capture(&fixture, 1, &mut machine);
        assert_eq!(packs(&machine), 0);
        assert_eq!(fs::read(config).unwrap(), before);
        assert!(!fs::exists(path(&fixture)).unwrap());
        assert_eq!(fixture.logged().len(), 1);
        assert!(fixture.logged()[0].contains("drain-pack"));
    }
}

// REQ-NFR-004. The one exception to leaving files of a newer version alone.
// model: Due.AStoreThatGrowsIsPacked
#[test]
fn a_note_that_cannot_be_read_counts_as_none() {
    for program in gits() {
        for bad in [
            vec![],
            vec![b'x'; 65_537],
            b"damaged".to_vec(),
            br#"{"kib":102401,"t":"packed","v":2}"#.to_vec(),
        ] {
            let fixture = Fixture::with_store("sha1");
            write(&path(&fixture), &bad);
            let mut machine = weight_changes(&fixture, &program, 102401, 204800);
            capture(&fixture, 1, &mut machine);
            assert_eq!((packs(&machine), note(&fixture)), (1, 204800));
            let mut machine = weight_changes(&fixture, &program, 204801, 204801);
            capture(&fixture, 2, &mut machine);
            assert_eq!(packs(&machine), 0);
            assert!(fixture.log().is_empty());
        }
    }
}

// REQ-NFR-004, REQ-CAPTURE-008. The look is the only new Git process.
// model: Due.NothingIsPackedForNothing
#[test]
fn a_drain_that_is_not_due_only_looks() {
    for program in gits() {
        let fixture = Fixture::with_store("sha1");
        let mut machine = Disturbed::on(Counted::new(&fixture, &program).host());
        capture(&fixture, 1, &mut machine);
        let looks = machine
            .git
            .iter()
            .filter(|cmd| cmd.contains("count-objects -v"))
            .count();
        assert_eq!((looks, packs(&machine)), (1, 0));
        assert!(!fs::exists(path(&fixture)).unwrap());
        let mut empty = Disturbed::on(Counted::new(&fixture, &program).host());
        fixture.drain_with(&mut empty);
        assert!(empty.git.is_empty(), "{:?}", empty.git);
    }
}

// REQ-STORE-007. Git must have a chance to read the loose copy.
// model: Store.WhatIsNeededIsNeverDeleted, Store.RefsNameWhatIsThere
#[test]
fn a_drain_that_packs_keeps_the_last_whole_copy() {
    crate::repair::whole_after_a_drain(false);
}

// REQ-STORE-007. Neither asking for files nor removing them is done without locks.
// model: Store.ADrainCanPack
#[test]
fn a_drain_that_packs_removes_what_is_no_object() {
    for program in gits() {
        for locked in [true, false] {
            let fixture = Fixture::with_store("sha1");
            let odd = format!("{}/objects/12/{}", fixture.store(), "ab".repeat(19));
            write(&odd, b"neither an object nor empty");
            let mut machine = weight_changes(&fixture, &program, 102401, 1024);
            machine.without_locks = !locked;
            capture(&fixture, 1, &mut machine);
            assert_eq!(fs::exists(&odd).unwrap(), !locked);
            let gc = machine.git.iter().find(|cmd| cmd.contains(" gc ")).unwrap();
            let prune = if locked {
                "--prune=2.weeks.ago"
            } else {
                "--prune=never"
            };
            assert!(gc.contains(prune), "{gc}");
            if locked {
                assert!(fixture.log().is_empty(), "{}", fixture.log());
            }
        }
    }
}

// REQ-CAPTURE-008. Malformed counts are not zero. No first note, and if the
// error is after the gc, no second note either. One report for each failure.
#[test]
fn a_failed_look_leaves_the_last_good_note() {
    for program in gits() {
        for missing in ["count", "size", "packs", "size-pack"] {
            let fixture = Fixture::with_store("sha1");
            let correct = weighs(102401);
            let text = String::from_utf8(correct.stdout.clone()).unwrap();
            let blank = text.replace(&format!("{missing}: "), &format!("{missing}: ?"));
            let mut machine = Disturbed::on(Counted::new(&fixture, &program).host());
            machine.counts = vec![answer(&blank)];
            capture(&fixture, 1, &mut machine);
            assert_eq!(packs(&machine), 0);
            assert!(!fs::exists(path(&fixture)).unwrap());
            assert_eq!(fixture.logged().len(), 1);
            let mut machine = Disturbed::on(Counted::new(&fixture, &program).host());
            machine.counts = vec![correct.clone(), correct, answer("")];
            capture(&fixture, 2, &mut machine);
            assert_eq!((packs(&machine), note(&fixture)), (1, 102401));
            assert_eq!(fixture.logged().len(), 2);
        }
    }
}
