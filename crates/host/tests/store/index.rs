//! A pack without its index: what a `git gc` leaves that ended between its two renames, and what one that is at work has for a
//! moment (REQ-STORE-007, DECISIONS D72).

use std::collections::BTreeSet;
use std::fs;

use register_host::Leftover::PackWithoutIndex;
use register_host::{
    BadPacks, Host, Limits, Locked, Needed, Output, Store, StoreError, Tidied, Unindexed, WhyNot,
};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::apply::leftovers;
use crate::make::{adding, link, session};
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

/// The packs that got no index.
fn paths(tidied: &Tidied) -> Vec<&str> {
    let packs = tidied.without_index.iter();
    packs.map(|pack| pack.path.as_str()).collect()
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
    pack_all(fixture)
}

/// Puts all that the store has into one pack.
fn pack_all(fixture: &Fixture) -> String {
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
            let tidied = tidy(&mut watched, &fixture, who);
            assert_eq!(paths(&tidied), [&*odd]);
            let why = &tidied.without_index[0].why;
            assert!(matches!(why, WhyNot::Refused(Some(said)) if said == "early EOF"));
            let expected = Tidied {
                without_index: tidied.without_index.clone(),
                ..Tidied::default()
            };
            assert_eq!(tidied, expected);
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

/// Takes the index of a pack away, and gives the path of the pack in the store.
fn lose_index(fixture: &Fixture, pack: &str) -> String {
    fs::remove_file(format!("{pack}.idx")).unwrap();
    let start = format!("{}/", fixture.layout.store());
    format!("{}.pack", pack.strip_prefix(&start).unwrap())
}

/// A host whose Git makes no index, though the pack is good.
fn short_of_memory(fixture: &Fixture) -> Watched {
    let mut watched = Watched::new(host(&fixture.code));
    let refused = Output {
        status: 128,
        stdout: b"x".to_vec(),
        stderr: b"warning: y\nfatal: Out of memory, realloc \x1b[31mfailed\n".to_vec(),
    };
    watched.refusal = Some(("index-pack", refused));
    watched
}

// REQ-STORE-007, REQ-INST-006, DECISIONS D90: that Git could not make the index says nothing about the pack. While a ref of the
// register needs what is in it, it stays, whoever asks, and what Git said is kept.
// model: Store.RefsNameWhatIsThere
#[test]
fn a_pack_that_a_ref_needs_stays_when_git_makes_no_index() {
    for format in FORMATS {
        let (mut fixture, pack) = packed(format);
        let head = fixture.store().ledger_head().unwrap().unwrap();
        let path = lose_index(&fixture, &pack);
        let bytes = fs::read(format!("{pack}.pack")).unwrap();
        for who in ALL {
            let tidied = tidy(&mut short_of_memory(&fixture), &fixture, who);
            let said = "Out of memory, realloc \x1b[31mfailed".to_string();
            let expected = Tidied {
                without_index: vec![Unindexed {
                    path: path.clone(),
                    why: WhyNot::Refused(Some(said)),
                }],
                needed: (who == Who::Person).then_some(Needed::ByRegister),
                ..Tidied::default()
            };
            assert_eq!(tidied, expected, "{who:?}");
            assert_eq!(fs::read(format!("{pack}.pack")).unwrap(), bytes);
        }
        let tidied = tidy(&mut host(&fixture.code), &fixture, Who::Person);
        assert_eq!((tidied.indexed, tidied.problem), (1, None));
        fixture.store().read_ledger(&head).unwrap();
    }
}

// REQ-INST-006, DECISIONS D90: a pack that is damaged stays too as long as a ref needs what was in it. When the refs that do
// are gone, it goes. A ref that nobody can read may need anything.
#[test]
fn a_damaged_pack_goes_only_when_every_ref_can_be_walked() {
    let (mut fixture, pack) = packed("sha1");
    let store = fixture.layout.store();
    let head = fixture.store().ledger_head().unwrap().unwrap();
    // The `git gc` of a person leaves the refs, and Git packs none that leads to what is not there.
    git_with(&store, &["pack-refs", "--all"], b"");
    lose_index(&fixture, &pack);
    let full = format!("{pack}.pack");
    let mut bytes = fs::read(&full).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    fs::remove_file(&full).unwrap();
    fs::write(&full, bytes).unwrap();
    let run = || {
        let tidied = tidy(&mut host(&fixture.code), &fixture, Who::Person);
        assert_eq!(tidied.problem, None);
        let is_there = fs::exists(&full).unwrap();
        assert_eq!(tidied.without_index.len(), usize::from(is_there));
        assert_eq!(tidied.removed.of(PackWithoutIndex), usize::from(!is_there));
        assert_eq!(tidied.needed.is_some(), is_there);
        tidied.needed
    };
    let (ours, others) = (Some(Needed::ByRegister), Some(Needed::ByOthers));
    assert_eq!(run(), ours, "the ledger needs it");
    // Nothing leads into it any more, but one ref cannot be read.
    let packed_refs = format!("{store}/packed-refs");
    let refs = fs::read_to_string(&packed_refs).unwrap();
    let kept: String = refs
        .lines()
        .filter(|line| !line.starts_with(head.as_str()))
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(&packed_refs, kept).unwrap();
    let broken = format!("{store}/refs/register/sessions/ab/x");
    fs::create_dir_all(broken.rsplit_once('/').unwrap().0).unwrap();
    fs::write(&broken, "garbage\n").unwrap();
    assert_eq!(run(), others, "a ref cannot be read");
    fs::remove_file(&broken).unwrap();
    for name in [LEDGER_REF, &session_ref(session(1).id().as_str()).unwrap()] {
        let own = format!("{store}/{name}");
        fs::create_dir_all(own.rsplit_once('/').unwrap().0).unwrap();
        fs::write(&own, "garbage\n").unwrap();
        assert_eq!(run(), ours, "{name}");
        fs::remove_file(&own).unwrap();
    }
    // One of a person counts too, whether the pack has what it names or not.
    let mine = format!("{store}/refs/heads/mine");
    fs::create_dir_all(mine.rsplit_once('/').unwrap().0).unwrap();
    fs::write(&mine, format!("{}\n", "1".repeat(40))).unwrap();
    assert_eq!(run(), others, "somebody else needs it");
    fs::write(&mine, "garbage\n").unwrap();
    assert_eq!(run(), others, "nobody knows what it needs");
    fs::remove_file(&mine).unwrap();
    assert_eq!(run(), None, "nobody needs it");
}

// REQ-INST-006, DECISIONS D90: two packs have no index, and Git refuses the first one, which nothing needs, while what a ref
// needs is in the second. The second gets its index first, so the refs can be walked.
#[test]
fn every_pack_is_given_its_index_before_one_is_judged() {
    let (mut fixture, pack) = packed("sha1");
    let path = lose_index(&fixture, &pack);
    // By name the damaged one comes first.
    let odd = "objects/pack/pack-0.pack";
    fs::write(format!("{}/{odd}", fixture.layout.store()), "PACK").unwrap();
    assert!(*odd < *path);
    let tidied = tidy(&mut host(&fixture.code), &fixture, Who::Person);
    assert_eq!(
        (tidied.indexed, tidied.removed.of(PackWithoutIndex)),
        (1, 1)
    );
    assert_eq!((tidied.without_index, tidied.problem), (vec![], None));
    let head = fixture.store().ledger_head().unwrap().unwrap();
    fixture.store().read_ledger(&head).unwrap();
}

// REQ-INST-006, DECISIONS D90: an index over all packs still names what is in a pack that lost its own. Git does not read the
// pack by it, so the pack is not called needless.
#[test]
fn the_index_over_all_packs_does_not_vouch_for_a_pack() {
    let (fixture, pack) = packed("sha1");
    let store = fixture.layout.store();
    git_with(&store, &["multi-pack-index", "write"], b"");
    let over_all = format!("{store}/objects/pack/multi-pack-index");
    assert!(fs::exists(&over_all).unwrap());
    let path = lose_index(&fixture, &pack);
    let tidied = tidy(&mut short_of_memory(&fixture), &fixture, Who::Person);
    assert_eq!(paths(&tidied), [&*path]);
    assert!(fs::exists(format!("{pack}.pack")).unwrap());
}

/// Writes a file of a `git gc` with a time so many nanoseconds before this one.
fn of_gc(fixture: &Fixture, name: &str, now: u64, age: u64) -> String {
    let path = format!("{}/{name}", fixture.layout.store());
    fs::write(&path, "1 another-machine").unwrap();
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_nanos(now - age);
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(time).unwrap();
    path
}

/// A time with whole seconds, which every file system keeps.
const NOW: u64 = 1_790_000_000_000_000_000;

fn at_now(fixture: &Fixture) -> Watched {
    let mut watched = Watched::new(host(&fixture.code));
    watched.time = Some(NOW);
    watched
}

// REQ-STORE-007, DECISIONS D80: a `git gc` that is at work can have the pack on its list of packs to delete, from when the pack
// still had its index. So the pack gets none beside its file, and the refs do not come to depend on it. Git respects a `gc.pid`
// for 12 hours, and a `gc.pid.lock` for ever. A person who says that nothing is running is not asked again.
// model: Store.RefsNameWhatIsThere
#[test]
fn a_pack_gets_no_index_while_a_gc_can_be_at_work() {
    let second = 1_000_000_000;
    let rows = [
        ("gc.pid", 0, true),
        ("gc.pid", 12 * HOUR, true),
        ("gc.pid", 12 * HOUR + second, false),
        ("gc.pid.lock", 1000 * HOUR, true),
    ];
    for (name, age, is_respected) in rows {
        for who in ALL {
            let (fixture, pack) = packed("sha1");
            let path = lose_index(&fixture, &pack);
            let file = of_gc(&fixture, name, NOW, age);
            let mut watched = at_now(&fixture);
            let tidied = tidy(&mut watched, &fixture, who);
            let is_given = !is_respected || who == Who::Person;
            assert_eq!(fs::exists(format!("{pack}.idx")).unwrap(), is_given);
            assert_eq!(
                (tidied.indexed, tidied.problem),
                (usize::from(is_given), None)
            );
            let why = WhyNot::GcAtWork(name.to_string());
            let waits = Unindexed { path, why };
            let expected = if is_given { vec![] } else { vec![waits] };
            assert_eq!(tidied.without_index, expected, "{name} {age} {who:?}");
            let is_removed = name == "gc.pid.lock" && who == Who::Person;
            assert_eq!(fs::exists(&file).unwrap(), !is_removed);
        }
    }
}

// REQ-STORE-007, DECISIONS D80: the look is just before the index gets its name. A `gc` that begins while Git makes the index
// is seen, and what was made goes.
#[test]
fn a_gc_that_begins_while_the_index_is_made_is_seen() {
    for name in ["gc.pid", "gc.pid.lock"] {
        let (fixture, pack) = packed("sha1");
        let path = lose_index(&fixture, &pack);
        let before = beside(&fixture);
        let mut watched = at_now(&fixture);
        let file = format!("{}/{name}", fixture.layout.store());
        watched.before = Some((
            "index-pack",
            Box::new(move || fs::write(&file, "1 another-machine").unwrap()),
        ));
        let tidied = tidy(&mut watched, &fixture, Who::WithLock);
        assert!(watched.before.is_none());
        let why = WhyNot::GcAtWork(name.to_string());
        assert_eq!(tidied.without_index, [Unindexed { path, why }]);
        assert_eq!(beside(&fixture), before);
    }
}

// REQ-STORE-007, DECISIONS D80: a look that fails is a problem and no answer, so the pack gets no index.
#[test]
fn a_look_for_a_gc_that_fails_gives_no_index() {
    for name in ["gc.pid", "gc.pid.lock"] {
        let (fixture, pack) = packed("sha1");
        let path = lose_index(&fixture, &pack);
        let mut watched = at_now(&fixture);
        watched.denied = Some(format!("{}/{name}", fixture.layout.store()));
        let tidied = tidy(&mut watched, &fixture, Who::WithLock);
        assert_eq!(paths(&tidied), [&*path]);
        assert_eq!(tidied.without_index[0].why, WhyNot::Failed);
        assert!(tidied.problem.is_some());
        assert!(!fs::exists(format!("{pack}.idx")).unwrap());
    }
}

// REQ-STORE-007, REQ-PRIV-002, DECISIONS D80: until then nobody packs, and a removal is not finished. Both name the pack and
// the file.
#[test]
fn nothing_is_removed_or_packed_while_a_pack_waits_for_its_index() {
    let (fixture, pack) = packed("sha1");
    let path = lose_index(&fixture, &pack);
    let file = "gc.pid".to_string();
    of_gc(&fixture, &file, NOW, HOUR);
    let expected = StoreError::PackWaits { path, file };
    let mut watched = at_now(&fixture);
    for lock in [Locked::Held, Locked::Unsupported] {
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        assert_eq!(store.remove_unreferenced(lock), Err(expected.clone()));
        assert_eq!(store.pack(lock), Err(expected.clone()));
    }
    let is_gc = |(args, _): &(Vec<String>, Vec<u8>)| args.contains(&"gc".to_string());
    assert!(!watched.git.iter().any(is_gc));
}

// REQ-STORE-007, DECISIONS D76, D80: a command that is about to pack and is no repair gives each pack its index first. The error is
// that one stays without, and why. It does not try one that Git refuses a second time.
// model: Store.APackWithoutItsIndexStays, Store.ADrainCanPack
#[test]
fn whoever_is_about_to_pack_gives_the_packs_their_indexes() {
    for lock in [Locked::Held, Locked::Unsupported] {
        let (fixture, pack) = packed("sha256");
        let mut watched = at_now(&fixture);
        let index = |watched: &mut Watched| {
            Store::new(watched, &fixture.layout, Limits::default()).index_packs(lock)
        };
        assert_eq!(index(&mut watched), Ok(0));
        let path = lose_index(&fixture, &pack);
        let file = of_gc(&fixture, "gc.pid", NOW, HOUR);
        let waits = StoreError::PackWaits {
            path,
            file: "gc.pid".to_string(),
        };
        assert_eq!(index(&mut watched), Err(waits));
        fs::remove_file(file).unwrap();
        assert_eq!(index(&mut watched), Ok(1));
        assert!(fs::exists(format!("{pack}.idx")).unwrap());

        let path = broken(&fixture);
        let before = tries(&watched);
        let expected = StoreError::PackWithoutIndex { path: path.clone() };
        assert_eq!(index(&mut watched), Err(expected));
        assert_eq!(tries(&watched), (before.0 + 1, before.1));
        assert!(fs::exists(format!("{}/{path}", fixture.layout.store())).unwrap());
    }
    let (fixture, _) = packed("sha1");
    let mut host = host(&fixture.code);
    let mut store = Store::new(&mut host, &fixture.layout, Limits::default());
    assert_eq!(store.index_packs(Locked::Busy), Err(StoreError::Busy));
}

/// Takes the index of the pack away and gives the store each of its objects as a single one too, as a `git gc` leaves them
/// that was killed between its two renames.
fn beside_loose_copies(fixture: &Fixture, pack: &str) -> String {
    let bytes = fs::read(format!("{pack}.pack")).unwrap();
    for ending in ["idx", "rev", "pack"] {
        let _ = fs::remove_file(format!("{pack}.{ending}"));
    }
    git_with(&fixture.layout.store(), &["unpack-objects", "-q"], &bytes);
    fs::write(format!("{pack}.pack"), bytes).unwrap();
    let start = format!("{}/", fixture.layout.store());
    format!("{}.pack", pack.strip_prefix(&start).unwrap())
}

/// What became of the file of a single object.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Copy {
    Whole,
    Holds(&'static str),
    /// Its end is lost. Git still says what it is and how large.
    Cut,
}

/// Damages the file of a single object of this kind: a transaction of the ledger has one of each.
fn damage(fixture: &Fixture, kind: &str, copy: Copy) {
    let store = fixture.layout.store();
    let path = single(fixture, kind);
    let mut parts = path.rsplit('/');
    let end = parts.next().unwrap();
    let id = format!("{}{end}", parts.next().unwrap());
    let mut content = fs::read(&path).unwrap();
    match copy {
        Copy::Whole => return,
        Copy::Holds(other) => content = other.as_bytes().to_vec(),
        Copy::Cut => content.truncate(content.len() - 4),
    }
    fs::remove_file(&path).unwrap();
    fs::write(path, content).unwrap();
    let size = git_with(&store, &["cat-file", "--batch-check"], id.as_bytes());
    assert_eq!(
        size.trim().ends_with("missing"),
        copy != Copy::Cut,
        "{size}"
    );
}

/// Changes a byte in the middle of a pack.
fn cripple(pack: &str) {
    let mut bytes = fs::read(pack).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    fs::remove_file(pack).unwrap();
    fs::write(pack, bytes).unwrap();
}

/// How often Git was asked for an index, and how often without the store.
fn tries(watched: &Watched) -> (usize, usize) {
    let of_index = |(args, _): &&(Vec<String>, Vec<u8>)| args.contains(&"index-pack".to_string());
    let tries = watched.git.iter().filter(of_index);
    let alone = tries
        .clone()
        .filter(|(args, _)| args[0].starts_with("--git-dir="));
    (tries.count(), alone.count())
}

/// The file of a single object of this kind.
fn single(fixture: &Fixture, kind: &str) -> String {
    let store = fixture.layout.store();
    let format = "--batch-check=%(objecttype) %(objectname)";
    let all = git_with(&store, &["cat-file", "--batch-all-objects", format], b"");
    let id = all.lines().find_map(|line| line.strip_prefix(kind));
    let (start, end) = id.unwrap().trim().split_at(2);
    format!("{store}/objects/{start}/{end}")
}

// REQ-STORE-007, REQ-INST-006, DECISIONS D96: Git compares what is in a pack with the copy that the store has, and stops at a
// damaged one. The pack is good all the same: a repair gives it its index. The damaged copy stays here, and the newer Git stops at one
// that was cut before it looks into the pack, and packs no store that has an empty one. What a repair does about it afterwards the
// tests of the command say.
#[test]
fn a_damaged_single_copy_does_not_speak_against_the_pack() {
    for git in gits() {
        for format in FORMATS {
            for copy in [Copy::Holds(""), Copy::Holds("garbage"), Copy::Cut] {
                for who in ALL {
                    let mut site = Noted::new(format, &git);
                    let pack = pack(&mut site.fixture);
                    let head = site.fixture.store().ledger_head().unwrap().unwrap();
                    beside_loose_copies(&site.fixture, &pack);
                    let file = single(&site.fixture, "blob");
                    damage(&site.fixture, "blob", copy);
                    let layout = &site.fixture.layout;
                    let mut own = site.host();
                    let mut store = Store::new(&mut own, layout, Limits::default());
                    assert!(store.read_ledger(&head).is_err());
                    let mut watched = Watched::new(own);
                    let tidied = tidy(&mut watched, &site.fixture, who);
                    let expected = Tidied {
                        indexed: 1,
                        ..Tidied::default()
                    };
                    assert_eq!(tidied, expected, "{format} {copy:?} {who:?}");
                    assert_eq!(tries(&watched), (2, 1));
                    assert!(fs::exists(format!("{pack}.pack")).unwrap());
                    assert!(fs::exists(format!("{pack}.idx")).unwrap());
                    let mut own = site.host();
                    let mut store = Store::new(&mut own, layout, Limits::default());
                    if copy != Copy::Cut {
                        store.read_ledger(&head).unwrap();
                    }
                    // Nothing but that file is in the way.
                    fs::remove_file(&file).unwrap();
                    store.read_ledger(&head).unwrap();
                    store.pack(Locked::Held).unwrap();
                    store.read_ledger(&head).unwrap();
                }
            }
        }
    }
}

// REQ-STORE-007, DECISIONS D96: only a repair tries twice. A removal leaves the pack, and what it
// says names the command that puts it right.
#[test]
fn a_removal_leaves_a_pack_that_git_refuses_to_a_repair() {
    let (mut fixture, pack) = packed("sha1");
    let path = beside_loose_copies(&fixture, &pack);
    damage(&fixture, "blob", Copy::Holds(""));
    let expected = StoreError::PackWithoutIndex { path };
    for lock in [Locked::Held, Locked::Unsupported] {
        let mut watched = Watched::new(host(&fixture.code));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        assert_eq!(store.remove_unreferenced(lock), Err(expected.clone()));
        assert_eq!(tries(&watched), (1, 0));
    }
    assert!(expected.to_string().contains("Run `git register repair`"));
    tidy(&mut host(&fixture.code), &fixture, Who::WithLock);
    let removed = fixture.store().remove_unreferenced(Locked::Held);
    assert_eq!(removed, Ok(()));
}

// REQ-STORE-007, DECISIONS D80 and D96: a `gc` that begins while Git makes the index for the second time is seen as well.
#[test]
fn a_gc_that_begins_during_the_second_try_is_seen() {
    let (fixture, pack) = packed("sha1");
    beside_loose_copies(&fixture, &pack);
    damage(&fixture, "blob", Copy::Holds(""));
    let mut watched = Watched::new(host(&fixture.code));
    let file = format!("{}/gc.pid.lock", fixture.layout.store());
    watched.before = Some((
        "--git-dir=/dev/null",
        Box::new(move || fs::write(file, "").unwrap()),
    ));
    let tidied = tidy(&mut watched, &fixture, Who::WithLock);
    assert!(watched.before.is_none());
    let why = &tidied.without_index[0].why;
    assert_eq!(*why, WhyNot::GcAtWork("gc.pid.lock".to_string()));
    assert!(!fs::exists(format!("{pack}.idx")).unwrap());
}

// REQ-INST-006, DECISIONS D96: a pack that is damaged itself is refused both times, and it stays while a ref leads to an object
// that is there and cannot be read: the pack can have the only good copy. That Git finds the name of the object is not enough.
// model: Store.RefsNameWhatIsThere
#[test]
fn a_damaged_pack_stays_beside_an_object_that_cannot_be_read() {
    for git in gits() {
        for format in FORMATS {
            for (kind, copy) in [
                ("blob", Copy::Holds("")),
                ("blob", Copy::Holds("garbage")),
                ("blob", Copy::Cut),
                ("tree", Copy::Holds("")),
                ("tree", Copy::Cut),
                ("blob", Copy::Whole),
            ] {
                let mut site = Noted::new(format, &git);
                let pack = pack(&mut site.fixture);
                let path = beside_loose_copies(&site.fixture, &pack);
                cripple(&format!("{pack}.pack"));
                damage(&site.fixture, kind, copy);
                for who in ALL {
                    let mut watched = Watched::new(site.host());
                    let tidied = tidy(&mut watched, &site.fixture, who);
                    assert_eq!(tries(&watched), (2, 1), "{who:?}");
                    if copy == Copy::Whole && who == Who::Person {
                        // Each object has a good copy, so nobody needs the pack.
                        assert_eq!(tidied.removed.of(PackWithoutIndex), 1);
                        assert_eq!(tidied.without_index, []);
                        continue;
                    }
                    assert_eq!(paths(&tidied), [&*path], "{kind} {copy:?} {who:?}");
                    let needed = (who == Who::Person).then_some(Needed::ByRegister);
                    assert_eq!(tidied.needed, needed, "{kind} {copy:?}");
                    let why = &tidied.without_index[0].why;
                    assert!(matches!(why, WhyNot::Refused(Some(_))), "{why:?}");
                    assert!(fs::exists(format!("{pack}.pack")).unwrap());
                }
            }
        }
    }
}

// REQ-STORE-007, REQ-INST-006, DECISIONS D96: one object that cannot be read is enough, whichever it is and wherever the walk
// comes by it.
// model: Store.RefsNameWhatIsThere
#[test]
fn a_damaged_pack_stays_whichever_blob_is_cut() {
    for git in gits() {
        for format in FORMATS {
            let mut site = Noted::new(format, &git);
            pack(&mut site.fixture);
            let head = site.fixture.store().ledger_head().unwrap();
            let links = (2..6).map(|number| link(number, 1, 0)).collect();
            moves(site.fixture.apply(&adding(head, links)));
            let pack = pack_all(&site.fixture);
            beside_loose_copies(&site.fixture, &pack);
            cripple(&format!("{pack}.pack"));
            let store = site.store();
            let format = "--batch-check=%(objecttype) %(objectname)";
            let all = git_with(&store, &["cat-file", "--batch-all-objects", format], b"");
            let blobs: Vec<&str> = all
                .lines()
                .filter_map(|line| line.strip_prefix("blob "))
                .collect();
            assert_eq!(blobs.len(), 6, "the format and five links");
            for blob in blobs {
                let (start, end) = blob.split_at(2);
                let file = format!("{store}/objects/{start}/{end}");
                let whole = fs::read(&file).unwrap();
                fs::remove_file(&file).unwrap();
                fs::write(&file, &whole[..whole.len() - 4]).unwrap();
                let tidied = tidy(&mut site.host(), &site.fixture, Who::Person);
                assert_eq!(tidied.needed, Some(Needed::ByRegister), "{blob} of {all}");
                assert!(fs::exists(format!("{pack}.pack")).unwrap());
                fs::write(&file, whole).unwrap();
            }
            let tidied = tidy(&mut site.host(), &site.fixture, Who::Person);
            assert_eq!((tidied.needed, paths(&tidied)), (None, vec![]));
            assert!(!fs::exists(format!("{pack}.pack")).unwrap());
        }
    }
}

// REQ-INST-006, DECISIONS D96: the reason is that of the second try. The first one can be about a damaged copy in the store, which
// says nothing about the pack.
#[test]
fn what_git_said_of_the_pack_alone_is_the_reason() {
    for git in gits() {
        let mut site = Noted::new("sha1", &git);
        let pack = pack(&mut site.fixture);
        beside_loose_copies(&site.fixture, &pack);
        damage(&site.fixture, "blob", Copy::Holds("garbage"));
        // Only the sum at its end is wrong, so Git comes by the damaged copy first.
        let pack = format!("{pack}.pack");
        let mut bytes = fs::read(&pack).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::remove_file(&pack).unwrap();
        fs::write(&pack, bytes).unwrap();
        let said = |place: &str| {
            let index = site.fixture.dir.at("by-hand.idx");
            let place = format!("--git-dir={place}");
            let output = std::process::Command::new(&git)
                .args([&place, "index-pack", "-o", &index, &pack])
                .output()
                .unwrap();
            assert!(!output.status.success());
            let text = String::from_utf8(output.stderr).unwrap();
            let last = text.lines().find_map(|line| line.strip_prefix("fatal: "));
            last.unwrap().to_string()
        };
        let (first, second) = (said(&site.store()), said("/dev/null"));
        assert_ne!(first, second);
        for who in ALL {
            let tidied = tidy(&mut site.host(), &site.fixture, who);
            let why = &tidied.without_index[0].why;
            assert_eq!(*why, WhyNot::Refused(Some(second.clone())), "{who:?}");
        }
    }
}

/// A commit with a file that nothing else has, in a pack of its own without an index. Gives the commit and the pack.
fn alone(fixture: &Fixture) -> (String, String) {
    let store = fixture.layout.store();
    let run = |args: &[&str], input: &str| {
        let printed = git_with(&store, args, input.as_bytes());
        printed.trim().to_string()
    };
    let blob = run(&["hash-object", "-w", "--stdin"], "only here");
    let tree = run(&["mktree"], &format!("100644 blob {blob}\tf\n"));
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
    let commit = run(&[&who[..], &["commit-tree", &tree, "-m", "x"]].concat(), "");
    let all = [&blob, &tree, &commit];
    let names: String = all.iter().map(|id| format!("{id}\n")).collect();
    let base = format!("{store}/objects/pack/pack");
    let pack = format!("{base}-{}", run(&["pack-objects", "-q", &base], &names));
    for id in all {
        let (start, end) = id.split_at(2);
        fs::remove_file(format!("{store}/objects/{start}/{end}")).unwrap();
    }
    fs::remove_file(format!("{pack}.idx")).unwrap();
    let _ = fs::remove_file(format!("{pack}.rev"));
    (commit, format!("{pack}.pack"))
}

// REQ-NFR-004, REQ-STORE-007, DECISIONS D96: whoever put a ref into the store needs what it leads to, and so does its `HEAD`.
// Only what no name leads to goes, on the word of a person.
#[test]
fn every_ref_of_the_store_and_its_head_keep_a_pack() {
    let own = session_ref(session(1).id().as_str()).unwrap();
    for (name, needed) in [
        (&own[..], Needed::ByRegister),
        ("refs/register/remotes/origin/ledger", Needed::ByOthers),
        ("refs/register/other", Needed::ByOthers),
        ("refs/heads/mine", Needed::ByOthers),
        ("refs/tags/v1", Needed::ByOthers),
        ("HEAD", Needed::ByOthers),
    ] {
        let (fixture, _) = packed("sha1");
        let (commit, pack) = alone(&fixture);
        let file = format!("{}/{name}", fixture.layout.store());
        let before = fs::read(&file).ok();
        fs::create_dir_all(file.rsplit_once('/').unwrap().0).unwrap();
        fs::write(&file, format!("{commit}\n")).unwrap();
        let run = || {
            let tidied = tidy(&mut short_of_memory(&fixture), &fixture, Who::Person);
            assert_eq!(tidied.problem, None, "{name}");
            let is_there = fs::exists(&pack).unwrap();
            assert_eq!(tidied.without_index.len(), usize::from(is_there));
            assert_eq!(tidied.needed, is_there.then_some(needed), "{name}");
            is_there
        };
        assert!(run(), "{name}");
        match before {
            Some(before) => fs::write(&file, before).unwrap(),
            None => fs::remove_file(&file).unwrap(),
        }
        assert!(!run(), "{name}");
    }
}

// REQ-STORE-007, DECISIONS D90 and D96: Git could not be asked, or not to its end. That is no answer about the pack, so it
// stays on the word of a person too, though no ref needs it.
#[test]
fn a_pack_that_git_was_not_asked_about_stays() {
    // Every store that is made like this gets the same calls.
    let damaged = || {
        let (fixture, _) = packed("sha1");
        let (_, pack) = alone(&fixture);
        cripple(&pack);
        (fixture, pack)
    };
    for try_number in [1, 2] {
        let (fixture, pack) = damaged();
        let mut watched = Watched::new(host(&fixture.code));
        tidy(&mut watched, &fixture, Who::Person);
        assert!(!fs::exists(&pack).unwrap(), "with an answer it goes");
        let calls = watched.log.iter().enumerate();
        let mut calls = calls.filter(|(_, call)| call.contains("index-pack"));
        let call = calls.nth(try_number - 1).unwrap().0 + 1;

        let (fixture, pack) = damaged();
        let mut watched = Watched::new(host(&fixture.code));
        watched.fault = Some((call, Fault::Fails));
        let tidied = tidy(&mut watched, &fixture, Who::Person);
        assert!(watched.log[call - 1].contains("index-pack"));
        assert_eq!(tidied.without_index[0].why, WhyNot::Failed, "{try_number}");
        assert!(tidied.problem.is_some() && fs::exists(&pack).unwrap());
    }
}

// REQ-NFR-005, DECISIONS D80: beside the file of a `gc` Git is not started at all, for a pack can be a large one. And what is
// said is what the pack waits for, not what Git thinks of it.
#[test]
fn nobody_makes_an_index_beside_a_gc() {
    for file in ["gc.pid", "gc.pid.lock"] {
        let fixture = Fixture::new("sha1");
        broken(&fixture);
        of_gc(&fixture, file, NOW, 0);
        for who in [Who::WithLock, Who::WithoutLocks] {
            let mut watched = at_now(&fixture);
            let tidied = tidy(&mut watched, &fixture, who);
            assert_eq!(tries(&watched), (0, 0));
            let why = &tidied.without_index[0].why;
            assert_eq!(*why, WhyNot::GcAtWork(file.to_string()));
        }
    }
}

/// The index of a pack in the newer form, and where the parts of it are for this many objects.
fn places(format: &str, index: &[u8]) -> (usize, usize, usize, usize) {
    let raw = if format == "sha1" { 20 } else { 32 };
    let count = u32::from_be_bytes(index[1028..1032].try_into().unwrap()) as usize;
    let ids = 8 + 1024;
    let checks = ids + count * raw;
    (raw, ids, checks, checks + count * 4)
}

// REQ-INST-006, DECISIONS D101 point 4 and D96 point 7: whether the pack is damaged or its index. `git show-index` takes several of these for
// good, and from a wrong place Git often reads another object. Nothing is written for the question, so nothing can be left of it.
// model: Store.WhatOthersNamedIsNeverDeleted
#[test]
fn a_damaged_index_is_told_from_a_damaged_pack() {
    type Harm = fn(&str, &mut Vec<u8>);
    let of_index: [(&str, Harm); 10] = [
        ("empty", |_, bytes| bytes.clear()),
        ("cut", |_, bytes| bytes.truncate(bytes.len() / 2)),
        ("without its end", |_, bytes| {
            bytes.truncate(bytes.len() - 40);
        }),
        ("another beginning", |_, bytes| bytes[..8].fill(b'x')),
        ("another table", |_, bytes| bytes[400..500].fill(0xff)),
        ("a wrong ID", |format, bytes| {
            let (_, ids, ..) = places(format, bytes);
            bytes[ids + 1] ^= 1;
        }),
        ("a wrong place", |format, bytes| {
            let (.., places) = places(format, bytes);
            bytes[places + 3] ^= 1;
        }),
        ("the place of another", |format, bytes| {
            let (.., places) = places(format, bytes);
            bytes.copy_within(places + 4..places + 8, places);
        }),
        ("a wrong check", |format, bytes| {
            let (_, _, checks, _) = places(format, bytes);
            bytes[checks] ^= 1;
        }),
        ("a wrong end", |_, bytes| {
            *bytes.last_mut().unwrap() ^= 1;
        }),
    ];
    let of_pack: [(&str, Harm); 3] = [
        ("bytes", |_, bytes| {
            let middle = bytes.len() / 2;
            bytes[middle..middle + 4]
                .iter_mut()
                .for_each(|byte| *byte ^= 0xff);
        }),
        ("cut", |_, bytes| bytes.truncate(bytes.len() / 2)),
        ("its end", |_, bytes| *bytes.last_mut().unwrap() ^= 1),
    ];
    for git in gits() {
        for format in FORMATS {
            let mut site = Noted::new(format, &git);
            let pack = pack(&mut site.fixture);
            let fixture = &site.fixture;
            let store = fixture.layout.store();
            let mut own = site.host();
            let index = format!("{pack}.idx");
            let listed = git_with(&store, &["show-index"], &fs::read(&index).unwrap());
            let ids = listed.lines().map(|line| line.split(' ').nth(1).unwrap());
            let ids: BTreeSet<String> = ids.map(str::to_string).collect();
            let in_store = |path: &str| path[store.len() + 1..].to_string();
            let mut ask = |what: &str| {
                let names = beside(fixture);
                let mut store = Store::new(&mut own, &fixture.layout, Limits::default());
                let bad = store.bad_packs(&ids).unwrap();
                assert_eq!(beside(fixture), names, "{what}");
                bad
            };
            // Git writes one or the other form, as the person configured it.
            for version in ["2", "1"] {
                let args = ["index-pack", &format!("--index-version={version}"), "-o"];
                for end in ["idx", "rev"] {
                    let _ = fs::remove_file(format!("{pack}.{end}"));
                }
                let file = format!("{pack}.pack");
                git_with(&store, &[&args[..], &[&index, &file]].concat(), b"");
                assert_eq!(ask("whole"), BadPacks::default(), "{version}");
                let whole = fs::read(&index).unwrap();
                for (what, harm) in of_index {
                    let is_shown =
                        version == "2" || ["empty", "cut", "a wrong end"].contains(&what);
                    if !is_shown {
                        continue;
                    }
                    let mut bytes = whole.clone();
                    harm(format, &mut bytes);
                    assert_ne!(bytes, whole, "{what}");
                    fs::remove_file(&index).unwrap();
                    fs::write(&index, bytes).unwrap();
                    let expected = BadPacks {
                        indexes: vec![in_store(&index)],
                        ..BadPacks::default()
                    };
                    assert_eq!(ask(what), expected, "{what}");
                }
                fs::write(&index, whole).unwrap();
            }
            let file = format!("{pack}.pack");
            let whole = fs::read(&file).unwrap();
            for (what, harm) in of_pack {
                let mut bytes = whole.clone();
                harm(format, &mut bytes);
                fs::remove_file(&file).unwrap();
                fs::write(&file, bytes).unwrap();
                let expected = BadPacks {
                    packs: vec![(in_store(&file), ids.clone())],
                    ..BadPacks::default()
                };
                assert_eq!(ask(what), expected, "{what}");
            }
        }
    }
}

// REQ-INST-006, REQ-NFR-004: a Git that ends for another reason says nothing about the pack. Neither of the two is called damaged.
#[test]
fn a_pack_that_git_did_not_get_through_is_not_called_damaged() {
    let (fixture, pack) = packed("sha1");
    let names = beside(&fixture);
    let index = format!("{pack}.idx");
    let index = index[fixture.layout.store().len() + 1..].to_string();
    for (status, said, expected) in [
        (
            128,
            "fatal: Out of memory, malloc failed\n",
            "Out of memory, malloc failed",
        ),
        (
            128,
            "fatal: unable to create thread: Resource temporarily unavailable\n",
            "unable to create thread: Resource temporarily unavailable",
        ),
        (-9, "", ""),
    ] {
        let mut watched = Watched::new(host(&fixture.code));
        let output = Output {
            status,
            stdout: Vec::new(),
            stderr: said.into(),
        };
        watched.refusal = Some(("index-pack", output));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let bad = store.bad_packs(&BTreeSet::new()).unwrap();
        let expected = BadPacks {
            undecided: vec![(index.clone(), expected.to_string())],
            ..BadPacks::default()
        };
        assert_eq!(bad, expected);
        assert_eq!(beside(&fixture), names);
    }
}
