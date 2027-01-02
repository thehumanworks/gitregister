//! Our writers beside a `git gc` that a person types in the store (REQ-STORE-007, REQ-LEDGER-001, DECISIONS D72, D80, D102). That
//! `gc` takes no lock of ours, so our steps can come at any place of its work. Here it is the real one, and it stops at such a place.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use register_core::ids::CommitId;
use register_core::record::Record;
use register_host::{Host, Limits, RealHost, Store, StoreError};
use register_kernel::names::LEDGER_REF;

use crate::make::{adding, entry, link, redacted, session, snapshot};
use crate::person::{Gc, Kind};
use crate::reader::{Noted, gits};
use crate::support::{git, plain_env};
use crate::{FORMATS, hold, moves};

/// What lies in the store when the `gc` begins.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Start {
    /// An import was killed three weeks ago. Its objects are in a pack, and nothing reaches them.
    Old,
    /// The same import was killed just now: its temporary refs are there.
    Temporary,
    /// The same, and a `repair` has packed everything else before.
    OnePack,
    /// Like the first, and an earlier `git gc` was killed too: that pack has no index.
    WithoutIndex,
}

/// What we do while the `gc` stands still.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ours {
    /// The import from before runs again. It writes what the store does not have.
    Import,
    /// A `repair`, and then that import.
    Repair,
    /// The same after somebody has removed the `gc.pid`, which none of ours does.
    RepairWithoutPid,
    /// A drain writes something of its own and packs, and then comes that import.
    Drain,
}

const TEXT: &str = "what the import brings\n";

/// The records of the import that was killed.
fn imported() -> Vec<Record> {
    let manifest = snapshot(&session(2), 2, &redacted(TEXT)).manifest;
    vec![entry(&manifest), link(2, 2, 0)]
}

/// Runs that import. It has the same time as before, so that its objects have the same names.
fn import(host: &mut RealHost) -> CommitId {
    let layout = host.discover().unwrap();
    let lock = hold(host, &layout);
    let mut store = Store::new(host, &layout, Limits::default());
    let text = redacted(TEXT);
    let mut plan = adding(store.ledger_head().unwrap(), imported());
    let new = vec![snapshot(&session(2), 2, &text)];
    plan.replace_session(&session(2), None, new).unwrap();
    let ledger = moves(store.apply(&plan, lock)).ledger.unwrap();
    host.unlock(&layout.lock()).unwrap();
    ledger
}

/// Adds one link.
fn add(host: &mut RealHost, number: u64) {
    let layout = host.discover().unwrap();
    let lock = hold(host, &layout);
    let mut store = Store::new(host, &layout, Limits::default());
    let plan = adding(store.ledger_head().unwrap(), vec![link(number, 1, 0)]);
    assert!(moves(store.apply(&plan, lock)).ledger.is_some());
    host.unlock(&layout.lock()).unwrap();
}

/// Packs as `repair` and a drain do it. A `git gc` at work is the only thing that may stop them.
fn pack(host: &mut RealHost, is_repair: bool) {
    let layout = host.discover().unwrap();
    let lock = hold(host, &layout);
    let mut store = Store::new(host, &layout, Limits::default());
    let indexed = match is_repair {
        true => store.tidy(lock).map(drop),
        false => store.index_packs(lock).map(drop),
    };
    let packed = indexed.and_then(|()| store.pack(lock).map(drop));
    let is_expected = matches!(
        &packed,
        Ok(()) | Err(StoreError::GcAtWork { .. } | StoreError::PackWaits { .. })
    );
    assert!(is_expected, "{packed:?}");
    host.unlock(&layout.lock()).unwrap();
}

/// A store with a `gc` of a person to come.
struct Beside {
    noted: Noted,
    program: PathBuf,
    start: Start,
    /// The ledger after the import.
    after: CommitId,
}

impl Beside {
    fn new(format: &str, program: &Path, start: Start) -> Beside {
        let noted = Noted::new(format, program);
        let store = noted.store();
        let ask = |args: &[&str]| git(&store, args).trim_end().to_string();
        // As an older version made it.
        let config = format!("{store}/config");
        for section in ["gc", "repack", "maintenance"] {
            ask(&["config", "--file", &config, "--remove-section", section]);
        }
        let mut host = noted.host();
        add(&mut host, 1);
        ask(&["repack", "-q", "-a", "-d"]);
        // Single objects, so that there is something to pack.
        add(&mut host, 3);
        if start == Start::OnePack {
            pack(&mut host, true);
        }
        let before = ask(&["rev-parse", LEDGER_REF]);
        let after = import(&mut host);

        // Now the import is undone, as if it had never come to moving its refs.
        let refs = ask(&[
            "for-each-ref",
            "--format=%(refname)",
            "refs/register/sessions",
        ]);
        let there = ask(&["rev-parse", &refs]);
        let new = [
            "rev-list",
            "--objects",
            after.as_str(),
            &there,
            "--not",
            &before,
        ];
        let objects = ask(&new);
        let ids: String = objects
            .lines()
            .map(|line| line.split(' ').next().unwrap().to_string() + "\n")
            .collect();
        let packs = format!("{store}/objects/pack/pack");
        let args = ["pack-objects", "-q", &packs];
        let name = crate::plant::git_with(&store, &args, ids.as_bytes());
        let pack = format!("{packs}-{}", name.trim_end());
        ask(&["prune-packed"]);
        ask(&["update-ref", LEDGER_REF, &before]);
        ask(&["update-ref", "-d", &refs]);
        if matches!(start, Start::Temporary | Start::OnePack) {
            for (name, id) in [("ledger", after.as_str()), ("session", &there)] {
                ask(&["update-ref", &format!("refs/register/tmp/5-6-7/{name}"), id]);
            }
        } else {
            let time = SystemTime::now() - Duration::from_secs(21 * 86_400);
            for end in ["pack", "idx"] {
                let path = format!("{pack}.{end}");
                fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
                let file = fs::File::options().write(true).open(&path).unwrap();
                file.set_modified(time).unwrap();
            }
        }
        if start == Start::WithoutIndex {
            fs::remove_file(format!("{pack}.idx")).unwrap();
        }
        // A drain of ours gives it what it lacks.
        let layout = &noted.fixture.layout;
        let mut writes = Store::new(&mut host, layout, Limits::default());
        assert_eq!(writes.write_keys(), Ok(true));
        let beside = Beside {
            program: program.to_path_buf(),
            noted,
            start,
            after,
        };
        copy(&store, &beside.kept());
        beside
    }

    fn kept(&self) -> String {
        self.noted.fixture.dir.at("kept")
    }

    /// Starts from the beginning, with these settings taken out, and does our part at one place of the `gc`. False when the `gc`
    /// has no such place. The error says what is lost.
    fn round(
        &self,
        kind: Kind,
        ours: Ours,
        place: usize,
        without: &[&str],
    ) -> Result<bool, String> {
        let store = self.noted.store();
        copy(&self.kept(), &store);
        let config = format!("{store}/config");
        for key in without {
            git(&store, &["config", "--file", &config, "--unset", key]);
        }
        let mut gc = Gc::start(&self.program, &store, kind, place);
        let Some(at) = gc.stops() else {
            return Ok(false);
        };
        let mut host = self.noted.host();
        match ours {
            Ours::Import => {}
            Ours::Repair => pack(&mut host, true),
            Ours::RepairWithoutPid => {
                fs::remove_file(format!("{store}/gc.pid")).unwrap();
                pack(&mut host, true);
            }
            Ours::Drain => {
                add(&mut host, 4);
                pack(&mut host, false);
            }
        }
        let reported = import(&mut host);
        // What was written is the same as before, but for what a drain added.
        assert_eq!(reported == self.after, ours != Ours::Drain);
        gc.go_on();
        let what = format!("{:?} {kind:?} {ours:?} at {place}, {at}", self.start);
        let is_there = self.check(&reported, ours);
        is_there.map_err(|lost| format!("{what}: {lost}"))?;
        Ok(true)
    }

    /// Whether everything is there that was reported, for a program that begins now.
    fn check(&self, reported: &CommitId, ours: Ours) -> Result<(), String> {
        let ask = |args: &[&str]| {
            let mut command = Command::new(&self.program);
            command.args(["-C", &self.noted.store()]).args(args);
            command.env_clear().envs(plain_env(Path::new("/dev/null")));
            let output = command.output().unwrap();
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_string();
            match output.status.success() {
                true => Ok(text(&output.stdout)),
                false => Err(text(&output.stderr)),
            }
        };
        let head = ask(&["rev-parse", LEDGER_REF])?;
        if head != reported.as_str() {
            return Err(format!("the ledger is at {head}"));
        }
        ask(&["fsck", "--strict"])?;
        let mut host = self.noted.host();
        let layout = &self.noted.fixture.layout;
        let mut store = Store::new(&mut host, layout, Limits::default());
        let ledger = store.read_ledger(reported).unwrap();
        let mut records = imported();
        records.extend([link(1, 1, 0), link(3, 1, 0)]);
        records.extend((ours == Ours::Drain).then(|| link(4, 1, 0)));
        assert_eq!(ledger.len(), records.len());
        for record in records {
            assert!(ledger.get(record.path()).is_some());
        }
        assert!(store.read_session(&session(2)).unwrap().is_some());
        // The next writer finds nothing in its way, whatever the `gc` left.
        add(&mut host, 5);
        Ok(())
    }

    /// Our part at every place of the `gc`. Gives how many there are, and what was lost.
    fn everywhere(&self, kind: Kind, ours: Ours, without: &[&str]) -> (usize, Vec<String>) {
        let mut lost = Vec::new();
        let mut place = 1;
        loop {
            match self.round(kind, ours, place, without) {
                Ok(true) => {}
                Ok(false) => return (place - 1, lost),
                Err(what) => lost.push(what),
            }
            place += 1;
            assert!(place < 100);
        }
    }
}

/// Copies a store with the times of its files, which tell how old an object is.
fn copy(from: &str, to: &str) {
    let _ = fs::remove_dir_all(to);
    let mut copy = Command::new("cp");
    assert!(copy.args(["-Rp", from, to]).status().unwrap().success());
}

// REQ-STORE-007, REQ-LEDGER-001: nothing that is reported is lost, no ref leads nowhere and the ledger does not go back, wherever our
// steps come between those of a person's `git gc`. The store was made by an older version, and a drain gave it its settings.
// model: Store.RefsNameWhatIsThere, Store.ReportedIsThere, Store.TheLedgerOnlyMovesForwards
#[test]
fn a_gc_of_a_person_beside_writers_loses_nothing() {
    std::thread::scope(|scope| {
        for (number, program) in gits().into_iter().enumerate() {
            for (start, all) in [
                (Start::Old, &[Ours::Import, Ours::Drain][..]),
                (Start::Temporary, &[Ours::Repair]),
                (Start::WithoutIndex, &[Ours::Repair, Ours::Drain]),
            ] {
                let program = program.clone();
                scope.spawn(move || {
                    let beside = Beside::new(FORMATS[number % 2], &program, start);
                    for ours in all {
                        for (kind, least) in [(Kind::Real, 6), (Kind::Halfway, 4)] {
                            let (places, lost) = beside.everywhere(kind, *ours, &[]);
                            assert!(places >= least, "{places} {kind:?}");
                            assert_eq!(lost, [""; 0], "{}", program.display());
                        }
                    }
                });
            }
        }
    });
}

// REQ-STORE-007, DECISIONS D72 rule 2: an import was killed more than two weeks ago and runs again beside a `git gc` that has already
// looked at the refs. It finds its objects and writes none, and the `gc` would delete them as old ones. The setting keeps them.
// model: Store.RefsNameWhatIsThere, Store.ReportedIsThere
#[test]
fn what_an_import_finds_again_stays_beside_a_gc() {
    for program in gits() {
        let beside = Beside::new("sha1", &program, Start::Old);
        // Not with the real `git repack`: it stops at the file that our import takes for one of a killed program.
        let (_, lost) = beside.everywhere(Kind::Halfway, Ours::Import, &["gc.pruneExpire"]);
        assert_eq!(lost.len(), 2, "{lost:?}");
        let (_, lost) = beside.everywhere(Kind::Halfway, Ours::Import, &[]);
        assert_eq!(lost, [""; 0], "{}", program.display());
    }
}

// REQ-STORE-007, DECISIONS D72 rule 1: a `git gc` has written its pack, with what the temporary refs of a killed import lead to, and not
// yet deleted the old ones. A `repair` that packed too would remove those refs, and without them its pack is the old one again, name and
// all. It would delete the new pack, and the `gc` then the old one. So it packs nothing while the `gc.pid` is there.
// model: Store.RefsNameWhatIsThere, Store.GcPidIsLeftToGit
#[test]
fn a_repair_packs_nothing_beside_a_gc() {
    for program in gits() {
        let beside = Beside::new("sha1", &program, Start::Temporary);
        for kind in [Kind::Real, Kind::Halfway] {
            let (_, lost) = beside.everywhere(kind, Ours::Repair, &[]);
            assert_eq!(lost, [""; 0], "{}", program.display());
        }
        let beside = Beside::new("sha1", &program, Start::OnePack);
        for kind in [Kind::Real, Kind::Halfway] {
            let (_, lost) = beside.everywhere(kind, Ours::Repair, &[]);
            assert_eq!(lost, [""; 0], "{}", program.display());
        }
        // The third place of the script: the new pack has its index, and the old one is there.
        let lost = beside.round(Kind::Halfway, Ours::RepairWithoutPid, 3, &[]);
        assert!(lost.is_err(), "{}", program.display());
    }
}

// REQ-STORE-007, DECISIONS D72 rule 3: a `git gc` has given its new pack its name and not yet the index. Nobody of ours takes that
// pack for one without a use: the `gc` goes on and deletes the old ones.
// model: Store.RefsNameWhatIsThere, Store.OnlyLeftoversAreRemoved
#[test]
fn a_pack_whose_index_comes_later_stays() {
    for program in gits() {
        for start in [Start::Old, Start::Temporary] {
            let beside = Beside::new("sha1", &program, start);
            for ours in [Ours::Import, Ours::Repair, Ours::Drain] {
                // The second place of the script.
                assert_eq!(beside.round(Kind::Halfway, ours, 2, &[]), Ok(true));
            }
        }
    }
}

// REQ-STORE-007, REQ-LEDGER-001, DECISIONS D72 rule 4: a `git gc` that packs the refs has the lock file of the ledger's ref. A writer of
// ours takes it for that of a killed one, removes it and moves the ledger. Then the `gc` deletes the ref, and the ledger is back
// where the packed one is. With the setting no `gc` of a person packs refs.
// model: Store.TheLedgerOnlyMovesForwards, Store.ReportedIsThere
#[test]
fn the_ledger_does_not_go_back_beside_a_gc() {
    for program in gits() {
        let beside = Beside::new("sha1", &program, Start::Old);
        for ours in [Ours::Import, Ours::Repair, Ours::Drain] {
            let without = beside.round(Kind::Refs, ours, 1, &["gc.packRefs"]);
            let lost = without.unwrap_err();
            assert!(lost.contains("the ledger is at "), "{lost}");
            // It never gets to that place.
            assert_eq!(beside.round(Kind::Refs, ours, 1, &[]), Ok(false));
        }
    }
}
