//! What `sync` does whose register somebody deletes while it works: it ends like any other command, makes no register again,
//! and neither the configuration nor the remote has anything of it from that moment on (ARCHITECTURE section 5.9).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::history::{in_step, mirror};
use super::*;
use crate::copy;
use crate::drain::{CLAUDE, CLAUDE_ID, claude};
use crate::make::link;
use crate::recorded::tombstone;
use crate::went::{NONE, none_is_there};

const FETCH: &str = "register.origin.fetch";

/// One of so many moments is tried where nothing changes. With 1 the test tries every moment, which takes minutes.
const STEP: usize = 13;

/// The commands of Git that change something. Just before and just after each of them the register always goes.
const CHANGES: [&str; 5] = ["push", "fetch", "fast-import", "update-ref", "--local"];

/// Two clones and their remote before a run of `a`, to be put back for each run.
struct Start {
    two: Two,
    copies: [(String, String); 3],
}

impl Start {
    /// The state that a run finds. The setting that a run by name makes at its end is not there.
    fn of(two: Two) -> Start {
        git(&two.a.code, &["config", "--local", "--unset", FETCH]);
        let places = [
            two.a.register(),
            two.remote.clone(),
            format!("{}/.git/config", two.a.code),
        ];
        let mut number = 0;
        let copies = places.map(|place| {
            number += 1;
            let kept = two.a.dir.at(&format!("start-{number}"));
            copy(&place, &kept);
            (place, kept)
        });
        Start { two, copies }
    }

    fn begin(&self) {
        for (place, kept) in &self.copies {
            copy(kept, place);
        }
    }

    /// Runs `sync` in `a` while somebody deletes the register just before the call `at`. With `git_goes_on` a Git that a
    /// drain had started makes the directories of its files again.
    fn run(&self, more: &[&str], at: usize, git_goes_on: bool) -> Went {
        self.begin();
        let two = &self.two;
        let mut machine = two.machine(&two.a);
        (machine.without_locks, machine.starts) = (true, true);
        let seen = Rc::new(RefCell::new(None));
        let (now, code, store) = (Rc::clone(&seen), two.a.code.clone(), two.a.store());
        let (remote, look) = (two.remote.clone(), outside);
        let delete = Box::new(move || {
            assert!(fs::exists(format!("{store}/HEAD")).unwrap());
            real(&code).remove_register().unwrap();
            if git_goes_on {
                fs::create_dir_all(format!("{store}/objects/pack")).unwrap();
            }
            *now.borrow_mut() = Some(look(&code, &remote));
        });
        machine.before_call = Some((at, delete));
        let ran = run_on(&[&["sync"], more].concat(), &mut machine);
        let of_git = machine.of_git.iter().position(|call| *call == at);
        let changes = machine.of_git.iter().zip(&machine.git);
        let changes = changes.filter(|(_, git)| git.split(' ').any(|word| CHANGES.contains(&word)));
        Went {
            ran,
            calls: machine.calls,
            changes: changes.map(|(call, _)| *call).collect(),
            command: of_git.map_or(String::new(), |one| machine.git[one].clone()),
            at_the_moment: seen.take(),
            after: outside(&two.a.code, &two.remote),
        }
    }
}

/// The settings of a clone and the refs of its remote: what a run without a register must leave alone.
type Outside = (String, Vec<(String, String)>);

fn outside(code: &str, remote: &str) -> Outside {
    let settings = fs::read_to_string(format!("{code}/.git/config")).unwrap();
    (settings, refs(remote, "refs/"))
}

struct Went {
    ran: Ran,
    calls: usize,
    /// Those that can have changed something in the store, on the remote or in the configuration.
    changes: Vec<usize>,
    /// The command of Git that the register went just before, if it was one.
    command: String,
    at_the_moment: Option<Outside>,
    after: Outside,
}

/// The remote has a session of the other clone that is new here, and one that this clone purged. This clone has another.
fn both_moved(git_program: PathBuf) -> Two {
    let two = in_step(git_program);
    two.b.did("codex:2", "two", 1, "HEAD");
    two.sync(&two.b, &[], 0);
    two.a.add(vec![tombstone("codex:1", None)]);
    two.a.did("codex:3", "three", 1, "HEAD");
    two
}

fn lost(git_program: PathBuf) -> Two {
    let two = in_step(git_program);
    mirror(&two);
    two.a.did("codex:3", "three", 1, "HEAD");
    two
}

fn replaced(git_program: PathBuf) -> Two {
    let two = in_step(git_program);
    two.plant(None, &[link(7, 7, 0)]);
    two.a.did("codex:3", "three", 1, "HEAD");
    two
}

/// How a state is made, and the arguments of the run that finds it.
type Case = (fn(PathBuf) -> Two, &'static [&'static str]);

// REQ-INST-004, REQ-INST-005, REQ-SYNC-003, REQ-SYNC-001: at whatever moment the register goes, there is the one sentence
// without the name of a remote before it, no register, no other setting, and nothing more on the remote.
#[test]
fn a_sync_whose_register_goes_says_that_there_is_none() {
    let cases: [Case; 5] = [
        (both_moved, &["origin"]),
        (both_moved, &["origin", "--dry-run"]),
        (both_moved, &["--json"]),
        (lost, &["origin", "--restore"]),
        (replaced, &["origin", "--accept"]),
    ];
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..cases.len() {
            scope.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::SeqCst)) {
                    for (turn, git_program) in gits().into_iter().enumerate() {
                        try_every_moment(case, turn, git_program);
                    }
                }
            });
        }
    });
}

fn try_every_moment((make, more): &Case, turn: usize, git_program: PathBuf) {
    let start = Start::of(make(git_program));
    if !more.contains(&"origin") {
        git(&start.two.a.code, &["config", "--local", FETCH, "true"]);
        copy(&start.copies[2].0, &start.copies[2].1);
    }
    let mut gone = none_is_there();
    if more.contains(&"--json") {
        gone.out = format!("{{\"error\":\"{NONE}\"}}\n");
    }
    let whole = start.run(more, usize::MAX, false);
    assert_eq!((whole.ran.status, &*whole.ran.err), (0, ""), "{more:?}");
    let is_dry = more.contains(&"--dry-run");
    assert_eq!(start.two.session_on_remote("codex:3").is_some(), !is_dry);
    let set = |went: &Went| went.after.0.contains("fetch = true");
    assert_eq!(set(&whole), !is_dry);
    // The other Git tries other ones.
    let is_tried = |at: &usize| {
        let is_close = |call: &usize| [*call, *call + 1].contains(at);
        at % STEP == turn || whole.changes.iter().any(is_close)
    };
    let mut tried = 0;
    for at in (1..=whole.calls).filter(is_tried) {
        // The two kinds of deletion take turns.
        tried += 1;
        let git_goes_on = (tried + turn).is_multiple_of(2);
        let went = start.run(more, at, git_goes_on);
        let place = format!("{more:?} {at} of {} {git_goes_on}", whole.calls);
        let place = format!("{place} before '{}': {:?}", went.command, went.ran);
        assert_eq!(went.ran, gone, "{place}");
        let register = start.two.a.register();
        assert_eq!(fs::exists(&register).unwrap(), git_goes_on, "{place}");
        // The directories of that Git, and nothing in them.
        let left = everything(&register)
            .into_keys()
            .map(|path| fs::metadata(path).unwrap());
        let is_dir: Vec<bool> = left.map(|left| left.is_dir()).collect();
        assert_eq!(
            is_dir,
            vec![true; if git_goes_on { 3 } else { 0 }],
            "{place}"
        );
        let before = went.at_the_moment.expect("the register was there");
        assert_eq!(went.after.1, before.1, "{place}");
        // The setting is the last thing that a run does, and nothing can be looked at between the last look and it.
        let sets = format!("config --local {FETCH} true");
        assert!(
            went.after.0 == before.0 || went.command.ends_with(&sets),
            "{place}"
        );
    }
}

// REQ-INST-004, REQ-SYNC-003: the same for a register that the command made itself. It looks once more before it enables
// anything.
#[test]
fn a_sync_that_loses_the_register_it_made_says_so() {
    let two = both_moved(gits()[0].clone());
    git(&two.a.code, &["config", "--unset", "register.origin.share"]);
    let begin = || {
        let _ = real(&two.a.code).remove_register();
        git(&two.a.code, &["config", "--local", FETCH, "false"]);
    };
    let run = |at: usize| {
        begin();
        let mut machine = two.machine(&two.a);
        (machine.without_locks, machine.starts) = (true, true);
        let was_there = Rc::new(RefCell::new(false));
        let (found, code, store) = (Rc::clone(&was_there), two.a.code.clone(), two.a.store());
        let delete = Box::new(move || {
            *found.borrow_mut() = fs::exists(format!("{store}/HEAD")).unwrap();
            real(&code).remove_register().unwrap();
        });
        machine.before_call = Some((at, delete));
        let ran = run_on(&["sync", "origin"], &mut machine);
        (ran, machine.calls, was_there.take())
    };
    let before = two.refs();
    let (ran, calls, _) = run(usize::MAX);
    assert_eq!((ran.status, &*ran.err), (0, ""), "{}", ran.out);
    let is_enabled = || git(&two.a.code, &["config", FETCH]).trim() == "true";
    assert!(is_enabled() && fs::exists(two.a.register()).unwrap());
    let mut said = 0;
    for at in 1..=calls {
        let (ran, _, was_there) = run(at);
        let place = format!("{at} of {calls}: {ran:?}");
        assert_eq!(fs::exists(two.a.register()).unwrap(), !was_there, "{place}");
        if was_there {
            assert_eq!(ran, none_is_there(), "{place}");
            assert_eq!(is_enabled(), at == calls, "{place}");
            said += 1;
        } else {
            assert_eq!(ran.status, 0, "{place}");
        }
    }
    assert!(said > 3, "{said} of {calls}");
    assert_eq!(two.refs(), before);
}

// REQ-INST-004, REQ-SYNC-003: the drain before it is a part of the command, so a register that goes meanwhile is not made
// again for the rest.
#[test]
fn a_register_that_goes_in_the_drain_before_a_sync_stays_deleted() {
    let two = both_moved(gits()[0].clone());
    let transcript = two.a.place("p/s.jsonl", CLAUDE);
    two.a.stop(1, &claude(CLAUDE_ID), &transcript);
    let before = outside(&two.a.code, &two.remote);
    let mut machine = two.machine(&two.a);
    (machine.without_locks, machine.drains) = (true, true);
    let (code, deleted) = (two.a.code.clone(), Rc::new(RefCell::new(false)));
    let is_deleted = Rc::clone(&deleted);
    machine.before_write = Some(Box::new(move |_| {
        deleted.replace(true);
        real(&code).remove_register().unwrap();
    }));
    assert_eq!(run_on(&["sync", "origin"], &mut machine), none_is_there());
    assert!(is_deleted.take() && !fs::exists(two.a.register()).unwrap());
    assert_eq!(outside(&two.a.code, &two.remote), before);
    assert!(machine.git.iter().all(|git| !git.contains("ls-remote")));
}

// REQ-INST-004, REQ-SYNC-003: no other remote is asked for a register that went.
#[test]
fn the_other_remotes_are_not_asked_any_more() {
    let two = both_moved(gits()[0].clone());
    git(&two.a.code, &["remote", "add", "other", &two.remote]);
    two.a.ok(&["share", "other", "all"]);
    let mut machine = two.machine(&two.a);
    machine.busy = 1;
    let code = two.a.code.clone();
    machine.instead_of_pause = Some(Box::new(move || {
        real(&code).remove_register().unwrap();
    }));
    assert_eq!(run_on(&["sync"], &mut machine), none_is_there());
    let looks = machine.git.iter().filter(|git| git.contains("ls-remote"));
    assert_eq!(looks.count(), 1, "{:?}", machine.git);
    // The register went while this one waited, and Git was not started again for anything.
    assert_eq!(machine.git_before_lock, [machine.git.len()]);
}

// REQ-STORE-007, REQ-INST-004: a `sync` waits for the lock while the register goes and the Git of a drain makes its
// directory again. It asks no more, because asking makes the file.
#[test]
fn a_waiting_sync_makes_no_lock_where_git_left_something() {
    for more in [&[][..], &["--dry-run"], &["--accept"], &["--restore"]] {
        let two = both_moved(gits()[0].clone());
        let mut machine = two.machine(&two.a);
        machine.busy = 1;
        let (code, store) = (two.a.code.clone(), two.a.store());
        machine.instead_of_pause = Some(Box::new(move || {
            real(&code).remove_register().unwrap();
            fs::create_dir_all(format!("{store}/objects/pack")).unwrap();
        }));
        let ran = run_on(&[&["sync", "origin"], more].concat(), &mut machine);
        assert_eq!(ran, none_is_there(), "{more:?}");
        assert_eq!((machine.pauses, machine.locked), (1, 1), "{more:?}");
        assert_eq!(two.a.names(""), ["store.git"], "{more:?}");
    }
}
