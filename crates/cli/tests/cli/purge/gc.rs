//! What a `git gc` left in the store, or one that is at work there: a purge leaves it alone, stays open and names it
//! (DECISIONS D72, D76, D80, D89).

use std::fs::File;
use std::time::{Duration, SystemTime};

use super::*;

const HOUR: u64 = 3_600;

impl Fixture {
    /// Writes such a file with a time so many seconds ago, and gives its path.
    fn has_file_of_gc(&self, name: &str, seconds: u64) -> String {
        let path = format!("{}/{name}", self.store());
        // As Git writes it. Of a process on another machine it cannot know whether it is alive.
        crate::write(&path, b"1 another-machine");
        let file = File::options().write(true).open(&path).unwrap();
        let time = SystemTime::now() - Duration::from_secs(seconds);
        file.set_modified(time).unwrap();
        path
    }
}

/// A machine with the time of the system: that of a file is compared with it.
fn now(two: &Two, one: &Fixture) -> Disturbed {
    let mut machine = two.machine(one);
    machine.now = register_host::Host::now(&crate::real(&one.code));
    machine
}

// REQ-PRIV-002, REQ-STORE-007: Git refuses to pack the store while a `git gc` lives there, and nobody but Git can tell whether
// it does. The purge does not remove the file, says which one it is, and is finished by the next command when it is gone.
#[test]
fn a_purge_beside_a_gc_stays_open_and_names_its_file() {
    for git_program in gits() {
        for (name, next) in [
            ("gc.pid", "Run the command again when it has ended."),
            ("gc.pid.lock", "repair --nothing-running"),
        ] {
            let two = Two::with_session("all", git_program.clone());
            let one = &two.a;
            let file = one.has_file_of_gc(name, 60);
            for command in [&["purge", SESSION][..], &["sync"], &["fetch"]] {
                let ran = run_on(command, &mut now(&two, one));
                assert_eq!(ran.status, 2, "{name} {command:?} {ran:?}");
                assert!(ran.err.contains(&format!("while {name} is")), "{ran:?}");
                assert!(ran.err.contains(next), "{ran:?}");
                assert_eq!(fs::read(&file).unwrap(), b"1 another-machine");
                assert!(one.is_open_here() && one.holds(MARKER));
            }
            if name == "gc.pid" {
                // Git takes over one that is older than 12 hours, and removes its own at the end.
                one.has_file_of_gc(name, 13 * HOUR);
            } else {
                let ran = run_on(&["repair", "--nothing-running"], &mut now(&two, one));
                assert_eq!(ran.status, 0, "{ran:?}");
            }
            assert_eq!(run_on(&["fetch"], &mut now(&two, one)).status, 0);
            assert!(!fs::exists(&file).unwrap());
            one.is_rid();
        }
    }
}

// REQ-STORE-007, REQ-PRIV-002: a pack that lost its index gets none while a `git gc` can have it on its list of packs to
// delete. Until then the pack stays, nobody packs, and both are named. The person who says that nothing is running has the
// index made.
// model: Store.RefsNameWhatIsThere
#[test]
fn a_pack_gets_no_index_beside_a_gc() {
    for git_program in gits() {
        for name in ["gc.pid", "gc.pid.lock"] {
            for is_purged in [true, false] {
                let two = Two::with_session("all", git_program.clone());
                let one = &two.a;
                let pack = super::left::without_index(one);
                let file = one.has_file_of_gc(name, 60);
                let command = if is_purged { "purge codex:1" } else { "repair" };
                let words: Vec<&str> = command.split(' ').collect();
                let mut machine = now(&two, one);
                let ran = run_on(&words, &mut machine);
                assert_eq!(ran.status, 2, "{ran:?}");
                assert!(!machine.git.iter().any(|git| git.contains(" gc ")));
                drop(machine);
                let said = format!("{}{}", ran.out, ran.err);
                let odd = pack.rsplit_once('/').unwrap().1;
                for word in [odd, name, "repair --nothing-running"] {
                    assert!(said.contains(word), "{word}: {said}");
                }
                assert!(!said.contains("cannot make one"), "{said}");
                assert!(fs::exists(&pack).unwrap() && fs::exists(&file).unwrap());
                assert!(!fs::exists(pack.replace(".pack", ".idx")).unwrap());

                let ran = run_on(&["repair", "--nothing-running"], &mut now(&two, one));
                assert!(ran.out.contains("made the index of 1 pack"), "{ran:?}");
                // A `gc.pid` stays, and Git refuses to pack beside it.
                let is_left = name == "gc.pid";
                assert_eq!(ran.status, 2 * u8::from(is_left), "{ran:?}");
                assert_eq!(fs::exists(&file).unwrap(), is_left);
            }
        }
    }
}
