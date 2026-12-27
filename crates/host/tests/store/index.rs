//! A pack without its index: what a `git gc` leaves that ended between its two renames, and what one that is at work has for a
//! moment (REQ-STORE-007, DECISIONS D72).

use std::fs;

use register_host::Leftover::PackWithoutIndex;
use register_host::{Host, Limits, Locked, Store, StoreError, Tidied};

use crate::apply::leftovers;
use crate::make::{adding, link};
use crate::plant::git_with;
use crate::reader::{Noted, gits};
use crate::watched::{Fault, Watched};
use crate::{FORMATS, Fixture, host, moves};

const HOUR: u64 = 3_600_000_000_000;

/// Who gives a pack its index.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Who {
    WithLock,
    WithoutLocks,
    /// A person who says that nothing else is running.
    Person,
}

const ALL: [Who; 3] = [Who::WithLock, Who::WithoutLocks, Who::Person];

fn tidy(host: &mut impl Host, fixture: &Fixture, who: Who) -> Tidied {
    let mut store = Store::new(host, &fixture.layout, Limits::default());
    let tidied = match who {
        Who::WithLock => store.tidy(Locked::Held),
        Who::WithoutLocks => store.tidy(Locked::Unsupported),
        Who::Person => store.tidy_undisturbed(),
    };
    tidied.unwrap()
}

/// How many such packs a look finds.
fn found(fixture: &Fixture) -> usize {
    let mut host = host(&fixture.code);
    let mut store = Store::new(&mut host, &fixture.layout, Limits::default());
    let of = |found: register_host::Leftovers| found.of(PackWithoutIndex);
    let counts = [Locked::Held, Locked::Unsupported].map(|lock| of(store.leftovers(lock).unwrap()));
    assert_eq!(counts[0], counts[1]);
    counts[0]
}

/// A store in one pack, and the path of that pack without its ending.
fn packed(format: &str) -> (Fixture, String) {
    let mut fixture = Fixture::new(format);
    let pack = pack(&mut fixture);
    (fixture, pack)
}

fn pack(fixture: &mut Fixture) -> String {
    moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    let store = fixture.layout.store();
    git_with(&store, &["gc", "-q"], b"");
    let names = fs::read_dir(format!("{store}/objects/pack")).unwrap();
    let mut names = names.map(|entry| entry.unwrap().path().to_str().unwrap().to_string());
    let pack = names.find(|name| name.ends_with(".pack")).unwrap();
    pack.strip_suffix(".pack").unwrap().to_string()
}

/// The names of the files beside the packs.
fn beside(fixture: &Fixture) -> Vec<String> {
    let names = fs::read_dir(format!("{}/objects/pack", fixture.layout.store())).unwrap();
    let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

/// A pack that no Git can read, by its path in the store.
fn broken(fixture: &Fixture) -> String {
    let path = "objects/pack/pack-7.pack";
    let full = format!("{}/{path}", fixture.layout.store());
    fs::create_dir_all(full.rsplit_once('/').unwrap().0).unwrap();
    fs::write(full, "PACK").unwrap();
    path.to_string()
}

// REQ-STORE-007: whoever tidies up gives the pack the index that it had, and the store is whole again.
#[test]
fn a_pack_without_its_index_gets_it() {
    for git in gits() {
        for (format, who) in FORMATS.into_iter().cycle().zip(ALL) {
            let mut site = Noted::new(format, &git);
            let pack = pack(&mut site.fixture);
            let mut own = site.host();
            let fixture = &mut site.fixture;
            let index = format!("{pack}.idx");
            let (before, names) = (fs::read(&index).unwrap(), beside(fixture));
            let head = fixture.store().ledger_head().unwrap().unwrap();
            fs::remove_file(&index).unwrap();
            assert_eq!(found(fixture), 1);
            assert!(fixture.store().ledger_head().is_err());

            let expected = Tidied {
                indexed: 1,
                ..Tidied::default()
            };
            assert_eq!(tidy(&mut own, fixture, who), expected, "{who:?}");
            assert_eq!(fs::read(&index).unwrap(), before);
            assert_eq!(beside(fixture), names);
            assert_eq!(found(fixture), 0);
            fixture.store().read_ledger(&head).unwrap();
            assert_eq!(tidy(&mut own, fixture, who), Tidied::default());
        }
    }
}

// REQ-STORE-007: a write leaves such a pack alone, whatever its age and whether or not Git could make the index.
// model: Store.OnlyLeftoversAreRemoved
#[test]
fn a_write_leaves_a_pack_without_its_index() {
    let mut fixture = Fixture::new("sha1");
    let odd = broken(&fixture);
    for (number, lock) in (1..).zip([Locked::Held, Locked::Unsupported]) {
        let head = fixture.store().ledger_head().unwrap();
        let mut watched = Watched::new(host(&fixture.code));
        watched.time = Some(host(&fixture.code).now() + 1000 * HOUR);
        let plan = adding(head, vec![link(number, 1, 0)]);
        moves(watched.apply(&fixture.layout, &plan, lock));
        let is_index = |(args, _): &(Vec<String>, Vec<u8>)| args.contains(&"index-pack".into());
        assert!(!watched.git.iter().any(is_index));
        assert!(fs::exists(format!("{}/{odd}", fixture.layout.store())).unwrap());
    }
}

// REQ-STORE-007: a pack for which Git cannot make an index stays and is named, at any age. Only the person who says that nothing is
// running gets rid of it.
#[test]
fn a_pack_that_cannot_get_an_index_stays_and_is_named() {
    let (fixture, pack) = packed("sha1");
    let odd = broken(&fixture);
    let names = beside(&fixture);
    for who in [Who::WithLock, Who::WithoutLocks] {
        for hours in [0, 1000] {
            let mut watched = Watched::new(host(&fixture.code));
            watched.time = Some(host(&fixture.code).now() + hours * HOUR);
            let expected = Tidied {
                without_index: vec![odd.clone()],
                ..Tidied::default()
            };
            assert_eq!(tidy(&mut watched, &fixture, who), expected);
            assert_eq!((beside(&fixture), found(&fixture)), (names.clone(), 1));
        }
    }
    // One of its own gets its index all the same.
    fs::remove_file(format!("{pack}.idx")).unwrap();
    let tidied = tidy(&mut host(&fixture.code), &fixture, Who::Person);
    assert_eq!(tidied.removed.of(PackWithoutIndex), 1);
    assert_eq!((tidied.indexed, tidied.without_index), (1, vec![]));
    assert_eq!(tidied.problem, None);
    assert!(!beside(&fixture).contains(&"pack-7.pack".to_string()));
    assert_eq!(beside(&fixture).len() + 1, names.len());
}

// REQ-STORE-007: a call that fails, or a kill after any of them, costs no pack: not even for the person who says that nothing is
// running, because that Git could not be asked says nothing about the pack. The next one ends the work.
#[test]
fn a_fault_while_the_index_is_made_costs_nothing() {
    for who in [Who::WithLock, Who::Person] {
        let mut told = 0;
        for call in 1.. {
            let (fixture, pack) = packed("sha1");
            let names = beside(&fixture);
            fs::remove_file(format!("{pack}.idx")).unwrap();
            let run = |fault| {
                let mut watched = Watched::new(host(&fixture.code));
                watched.fault = Some((call, fault));
                let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
                let tidied = match who {
                    Who::Person => store.tidy_undisturbed(),
                    _ => store.tidy(Locked::Held),
                };
                (tidied, watched.calls)
            };
            let (tidied, calls) = run(Fault::Fails);
            if calls < call {
                break;
            }
            assert!(fs::exists(format!("{pack}.pack")).unwrap(), "{call}");
            if !fs::exists(format!("{pack}.idx")).unwrap() {
                let is_told = tidied.is_err() || tidied.is_ok_and(|one| one.problem.is_some());
                assert!(is_told, "{call}");
                told += 1;
            }
            let left = leftovers(&fixture);
            assert!(!left.iter().any(|path| path.contains("tmp_")), "{left:?}");
            let _ = fs::remove_file(format!("{pack}.idx"));
            let _ = run(Fault::EndsAfter);
            assert!(fs::exists(format!("{pack}.pack")).unwrap(), "{call}");
            tidy(&mut host(&fixture.code), &fixture, who);
            assert_eq!(beside(&fixture), names, "{call}");
            assert_eq!(leftovers(&fixture), [""; 0], "{call}");
        }
        assert!(told > 1, "{told}");
    }
}

// REQ-STORE-007: the `git gc` that made the pack ends while Git makes the index. It has given the pack its own, or a later one has
// deleted the pack: there is nothing to name then.
#[test]
fn a_pack_that_somebody_settles_meanwhile_is_not_named() {
    for is_removed in [true, false] {
        let fixture = Fixture::new("sha1");
        let full = format!("{}/{}", fixture.layout.store(), broken(&fixture));
        let mut watched = Watched::new(host(&fixture.code));
        let pack = full.clone();
        watched.before = Some((
            "index-pack",
            Box::new(move || match is_removed {
                true => fs::remove_file(&pack).unwrap(),
                false => fs::write(pack.replace(".pack", ".idx"), "of Git").unwrap(),
            }),
        ));
        let tidied = tidy(&mut watched, &fixture, Who::Person);
        assert!(watched.before.is_none());
        assert_eq!(tidied, Tidied::default());
        assert_eq!(fs::exists(&full).unwrap(), !is_removed);
    }
}

// REQ-STORE-007, REQ-PRIV-002: what such a pack has cannot be told, so a removal is not finished and the store is not packed.
#[test]
fn nothing_is_removed_or_packed_beside_a_pack_that_cannot_get_an_index() {
    let fixture = Fixture::new("sha1");
    let path = broken(&fixture);
    let expected = StoreError::PackWithoutIndex { path };
    for lock in [Locked::Held, Locked::Unsupported] {
        let mut watched = Watched::new(host(&fixture.code));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        assert_eq!(store.remove_unreferenced(lock), Err(expected.clone()));
        assert!(!watched.log.iter().any(|call| call.contains(" gc ")));
    }
}
