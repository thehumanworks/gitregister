//! A `repair` or the drain of a hook beside a `git gc` that a person types in the store, and then an `import` or a `sync`
//! (REQ-STORE-007, DECISIONS D80). Our writers at every place of such a `gc` are in the tests of the host.

use crate::person::{Gc, Kind};
use crate::sync::Two;

use super::*;

/// Puts everything that the store has into one pack without an index, and the register back to how it was before. This is what is
/// left when a command and later a `git gc` were killed. Gives the path of the pack.
fn undo(one: &Fixture, before: &str) -> String {
    let store = one.store();
    git(&store, &["repack", "-q", "-a", "-d"]);
    let packs = format!("{store}/objects/pack");
    let names = fs::read_dir(&packs).unwrap();
    let mut names = names.map(|entry| entry.unwrap().path());
    let pack = names.find(|path| path.extension().unwrap() == "pack");
    let pack = pack.unwrap().into_os_string().into_string().unwrap();
    let aside = one.dir.at("aside.pack");
    fs::rename(&pack, &aside).unwrap();
    copy(before, &one.register());
    fs::rename(aside, &pack).unwrap();
    pack
}

// REQ-STORE-007, REQ-INST-006, DECISIONS D80: a pack lost its index to a killed `git gc`. Another `gc` of a person has it on its list, as
// that of Git 2.34 does, and will delete it. If a `repair` or the drain of a hook gave it an index meanwhile, the next `import` or
// `sync` would find its objects there and bring none, and report what the `gc` then takes away.
// model: Store.RefsNameWhatIsThere, Store.ReportedIsThere, Store.APackWithoutItsIndexStays, Store.TheStateSaysNoMoreThanTheStore
#[test]
fn a_pack_on_the_list_of_a_gc_gets_no_index() {
    for program in &gits() {
        for then in ["import", "sync"] {
            for is_repair in [true, false] {
                let two = Two::sharing("all", program.clone());
                two.a.did("codex:7", "from the other one", 1, "HEAD");
                two.sync(&two.a, &[], 0);
                let one = &two.b;
                one.did("codex:8", "of its own", 1, "HEAD");
                let transcript = one.place("p/s.jsonl", CLAUDE);
                let words = match then {
                    "import" => vec!["import", &transcript],
                    _ => vec!["sync"],
                };
                let before = one.dir.at("before");
                copy(&one.register(), &before);
                assert_eq!(two.run(one, &words).status, 0);
                let pack = undo(one, &before);
                let index = pack.replace(".pack", ".idx");

                // It stops when its new pack is whole and it has not yet deleted those of its list.
                let mut gc = Gc::start(program, &one.store(), Kind::Halfway, 3);
                assert_eq!(gc.stops().as_deref(), Some("indexed"));
                let mut machine = two.machine(one);
                // The time of its file is compared with that of the machine.
                machine.now = register_host::Host::now(&crate::real(&one.code));
                if is_repair {
                    let ran = run_on(&["repair"], &mut machine);
                    assert_eq!(ran.status, 2, "{}", ran.out);
                    assert!(ran.out.contains("gc.pid"), "{}", ran.out);
                } else {
                    let other = one.place("c/s.jsonl", CODEX);
                    one.stop(1, &codex(CODEX_ID), &other);
                    one.drain_with(&mut machine);
                    assert_eq!(one.logged(), ["drain-pack unreadable"]);
                }
                drop(machine);
                assert!(!fs::exists(&index).unwrap());
                let ran = two.run(one, &words);
                assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{then}");
                gc.go_on();

                assert!(!fs::exists(&pack).unwrap(), "it was on the list");
                let what = format!("{then} {is_repair} {}", program.display());
                git(one.store(), &["fsck", "--strict"]);
                assert_eq!(two.run(one, &["verify", "--full"]).status, 0, "{what}");
                if then == "import" {
                    assert_eq!(one.stored(&claude(CLAUDE_ID)), [CLAUDE], "{what}");
                } else {
                    // The transcript stays on the remote until somebody asks for it.
                    assert_eq!(one.current(&codex("7")).len(), 1, "{what}");
                }
                if !is_repair {
                    assert_eq!(one.stored(&codex(CODEX_ID)).len(), 1, "{what}");
                    assert!(one.queued().is_empty());
                }
                // Nothing is known as recorded that is not there: the same again changes nothing.
                assert_eq!(two.run(one, &words).status, 0, "{what}");
                assert_eq!(two.run(one, &["repair"]).status, 0, "{what}");
            }
        }
    }
}

// REQ-STORE-007, REQ-CAPTURE-008, DECISIONS D72: the drain of a hook at every place of a `git gc` of a person. What was asked for is in the
// store with both halves when the `gc` has ended, or waits, and a state file that calls a capture recorded is right.
// model: Store.QueuedIsNeverLost, Store.TheStateSaysNoMoreThanTheStore, Store.RefsNameWhatIsThere
#[test]
fn a_drain_beside_a_gc_loses_no_event() {
    for (number, program) in gits().iter().enumerate() {
        let fixture = Fixture::with_store(["sha1", "sha256"][number % 2]);
        let (first, second) = (claude(CLAUDE_ID), codex(CODEX_ID));
        let paths = [("p/s.jsonl", CLAUDE), ("c/s.jsonl", CODEX)];
        let [one, other] = paths.map(|(name, content)| fixture.place(name, content));
        fixture.stop(1, &first, &one);
        fixture.drain();
        fixture.wait_for_lock();
        fixture.stop(2, &second, &other);
        let start = fixture.dir.at("start");
        copy(&fixture.register(), &start);
        for (kind, least) in [(Kind::Real, 6), (Kind::Halfway, 4), (Kind::Refs, 0)] {
            for place in 1.. {
                copy(&start, &fixture.register());
                let mut gc = Gc::start(program, &fixture.store(), kind, place);
                let Some(at) = gc.stops() else {
                    assert!(place > least, "{kind:?} has only {place}");
                    break;
                };
                let what = format!("{} {kind:?} {place}, {at}", program.display());
                let drain = || {
                    let mut machine = Disturbed::on(Counted::new(&fixture, program).host());
                    machine.now = register_host::Host::now(&crate::real(&fixture.code));
                    fixture.drain_with(&mut machine);
                };
                drain();
                gc.go_on();
                let is_there = || {
                    assert!(fixture.queued().is_empty(), "{what}");
                    assert_eq!(fixture.stored(&first), [CLAUDE], "{what}");
                    assert_eq!(fixture.stored(&second).len(), 1, "{what}");
                    git(fixture.store(), &["fsck", "--strict"]);
                    let checked = fixture.run(&["verify", "--full"]);
                    assert_eq!(checked.status, 0, "{what}: {}", checked.out);
                };
                is_there();
                // The same is said again. Whoever believes a state file writes nothing for it.
                fixture.stop(3, &first, &one);
                fixture.stop(4, &second, &other);
                drain();
                is_there();
            }
        }
    }
}
