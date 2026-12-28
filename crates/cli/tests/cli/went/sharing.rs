//! The same for the commands that share the register. A setting that one of them wrote before the register went stays: a key
//! without a register is what every deletion leaves, and without a consent nothing is sent for it.

use std::cell::Cell;
use std::fs;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use register_kernel::names::LEDGER_REF;

use super::{NONE, none_is_there, run_while};
use crate::disturbed::Disturbed;
use crate::import::EXAMPLE;
use crate::{Fixture, copy, git, real, run_on};

/// A repository with a register, whose `origin` and `other` have a ledger that is not fetched yet.
struct Shared {
    fixture: Fixture,
    /// A copy of the register.
    start: String,
}

impl Shared {
    fn new() -> Shared {
        let fixture = Fixture::with_store("sha1");
        fixture.imported(EXAMPLE);
        for name in ["origin", "other"] {
            let remote = fixture.dir.at(&format!("{name}.git"));
            git("/", &["init", "-q", "--bare", &remote]);
            git(&fixture.code, &["remote", "add", name, &remote]);
            let to = format!("{LEDGER_REF}:{LEDGER_REF}");
            git(fixture.store(), &["push", "-q", &remote, &to]);
        }
        let start = fixture.dir.at("start");
        copy(&fixture.register(), &start);
        Shared { fixture, start }
    }

    /// Puts the register back, and only these settings.
    fn begin(&self, settings: &[(&str, &str)]) {
        let _ = fs::remove_dir_all(self.fixture.register());
        copy(&self.start, &self.fixture.register());
        for line in self.settings() {
            let (key, _) = line.split_once('=').unwrap();
            git(&self.fixture.code, &["config", "--local", "--unset", key]);
        }
        for (key, value) in settings {
            git(&self.fixture.code, &["config", "--local", key, value]);
        }
    }

    fn settings(&self) -> Vec<String> {
        let all = git(&self.fixture.code, &["config", "--local", "--list"]);
        let ours = all.lines().filter(|line| line.starts_with("register."));
        ours.map(str::to_string).collect()
    }

    fn own_files(&self) -> usize {
        let entries = fs::read_dir(self.fixture.register());
        let entries = entries.into_iter().flatten();
        entries
            .filter(|entry| entry.as_ref().unwrap().file_name() != "store.git")
            .count()
    }
}

const FETCH: &str = "register.origin.fetch";
const SHARE: &str = "register.origin.share";

/// A command, and the settings before it.
type Case<'a> = (&'a [&'a str], &'a [(&'a str, &'a str)]);

// REQ-INST-004, REQ-INST-005, REQ-SYNC-007, REQ-SYNC-002: at whatever moment the register goes, there is the one sentence
// without the name of a remote before it, and no file of ours.
#[test]
fn a_sharing_command_whose_register_goes_says_that_there_is_none() {
    let cases: [Case; 6] = [
        (&["fetch", "origin"], &[]),
        (&["fetch", "origin", "--json"], &[(FETCH, "false")]),
        (
            &["fetch"],
            &[(FETCH, "true"), ("register.other.fetch", "true")],
        ),
        (&["share", "origin"], &[]),
        (&["share", "origin", "ledger"], &[]),
        (
            &["share", "origin", "all", "--commits", "other"],
            &[
                (SHARE, "none"),
                (FETCH, "false"),
                ("register.origin.commits", "origin"),
            ],
        ),
    ];
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let shared = Shared::new();
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::SeqCst)) {
                    try_every_moment(&shared, case);
                }
            });
        }
    });
}

fn try_every_moment(shared: &Shared, (arguments, settings): &Case) {
    let mut gone = none_is_there();
    if arguments.contains(&"--json") {
        gone.out = format!("{{\"error\":\"{NONE}\"}}\n");
    }
    let fixture = &shared.fixture;
    shared.begin(settings);
    let (ran, calls, _) = run_while(fixture, arguments, usize::MAX, false);
    assert_eq!((ran.status, &*ran.err), (0, ""), "{arguments:?}");
    // What only shows something, and makes nothing, never looks whether there is a register.
    let creates = arguments.len() > 2 || arguments[0] == "fetch";
    let (mut said, mut has_looked) = (0, false);
    for (at, git_goes_on) in (1..=calls).flat_map(|at| [(at, false), (at, true)]) {
        shared.begin(settings);
        let (ran, _, was_there) = run_while(fixture, arguments, at, git_goes_on);
        let place = format!("{arguments:?} {at} of {calls} {git_goes_on}: {ran:?}");
        assert!(was_there, "{place}");
        if fs::exists(format!("{}/HEAD", fixture.store())).unwrap() {
            // It had not looked for the register yet, so it made one and did its work there.
            assert!(creates && !has_looked && ran.status == 0, "{place}");
            continue;
        }
        has_looked |= !git_goes_on;
        assert_eq!(shared.own_files(), 0, "{place}");
        assert_eq!(ran, gone, "{place}");
        said += 1;
    }
    assert!(said > calls / 2, "{arguments:?}: {said} of {calls}");
}

// REQ-SYNC-002, REQ-INST-004: to stop needs no register, so at whatever moment it goes the sharing is stopped and the answer
// says so, as it does where there never was one.
#[test]
fn a_stop_whose_register_goes_has_stopped() {
    let shared = Shared::new();
    let fixture = &shared.fixture;
    let stop = &["share", "origin", "none", "--json"][..];
    let begin = || {
        shared.begin(&[]);
        fixture.ok(&["share", "origin", "all"]);
    };
    begin();
    real(&fixture.code).remove_register().unwrap();
    let without = fixture.run(stop);
    assert_eq!((without.status, &*without.err), (0, ""));
    assert!(without.out.contains("\"result\":\"stopped\""));
    begin();
    let (_, calls, _) = run_while(fixture, stop, usize::MAX, false);
    for (at, git_goes_on) in (1..=calls).flat_map(|at| [(at, false), (at, true)]) {
        begin();
        let (ran, _, was_there) = run_while(fixture, stop, at, git_goes_on);
        let place = format!("{at} of {calls} {git_goes_on}");
        assert!(was_there, "{place}");
        assert_eq!(ran, without, "{place}");
        assert!(
            shared.settings().contains(&format!("{SHARE}=none")),
            "{place}"
        );
        assert_eq!(shared.own_files(), 0, "{place}");
    }
}

// REQ-INST-004, REQ-SYNC-002: `share` looks for the register before each of its three keys, so of those only one can come
// after the register went: that of the moment itself.
#[test]
fn a_share_whose_register_goes_sets_no_other_key() {
    let shared = Shared::new();
    let fixture = &shared.fixture;
    let mut most = 0;
    for at in 1.. {
        shared.begin(&[]);
        let mut machine = Disturbed::new(&fixture.code);
        machine.without_locks = true;
        let config = format!("{}/.git/config", fixture.code);
        let keys = move || {
            let text = fs::read_to_string(&config).unwrap();
            let keys = ["share = ", "fetch = true", "commits = "];
            keys.iter().filter(|key| text.contains(*key)).count()
        };
        let when_it_went = Rc::new(Cell::new(None));
        let (went, look, code) = (Rc::clone(&when_it_went), keys.clone(), fixture.code.clone());
        let delete = Box::new(move || {
            real(&code).remove_register().unwrap();
            went.set(Some(look()));
        });
        machine.before_call = Some((at, delete));
        let arguments = ["share", "origin", "all", "--commits", "other"];
        let ran = run_on(&arguments, &mut machine);
        let Some(before) = when_it_went.get() else {
            assert_eq!((ran.status, keys()), (0, 3), "{ran:?}");
            break;
        };
        if fs::exists(format!("{}/HEAD", fixture.store())).unwrap() {
            // It had not looked for the register yet, and made one.
            continue;
        }
        assert_eq!(ran, none_is_there(), "{at}");
        assert!(keys() <= before + 1, "{at}: {before} and then {}", keys());
        most = most.max(before);
    }
    assert!(most > 1, "it went between the keys too");
}

// REQ-SYNC-002: somebody deletes only what is known of the remotes. The place of this one is then not taken for that of
// another whose name differs in its letters, so the user can agree again.
#[test]
fn a_share_without_the_state_of_its_remote_agrees_again() {
    let shared = Shared::new();
    let fixture = &shared.fixture;
    let state = format!("{}/state", fixture.register());
    for at in 1.. {
        shared.begin(&[]);
        fixture.ok(&["share", "origin", "ledger"]);
        let mut machine = Disturbed::new(&fixture.code);
        let place = state.clone();
        machine.before_call = Some((at, Box::new(move || fs::remove_dir_all(&place).unwrap())));
        let ran = run_on(&["share", "origin", "all"], &mut machine);
        assert_eq!((ran.status, &*ran.err), (0, ""), "{at}: {ran:?}");
        if machine.calls < at {
            break;
        }
    }
}

// REQ-INST-004: the same for a register that the command made itself. It looks once more before it enables anything.
#[test]
fn a_sharing_command_that_loses_the_register_it_made_says_so() {
    let shared = Shared::new();
    let fixture = &shared.fixture;
    for arguments in [&["fetch", "origin"][..], &["share", "origin", "ledger"]] {
        shared.begin(&[]);
        real(&fixture.code).remove_register().unwrap();
        let (ran, calls, _) = run_while(fixture, arguments, usize::MAX, false);
        assert_eq!((ran.status, &*ran.err), (0, ""));
        let (mut said, mut enabled_nothing) = (0, 0);
        for at in 1..=calls {
            shared.begin(&[]);
            real(&fixture.code).remove_register().unwrap();
            let (ran, _, was_there) = run_while(fixture, arguments, at, false);
            let place = format!("{arguments:?} {at} of {calls}: {ran:?}");
            assert_eq!(
                fs::exists(fixture.register()).unwrap(),
                !was_there,
                "{place}"
            );
            if was_there {
                assert_eq!(ran, none_is_there(), "{place}");
                let is_enabled = !shared.settings().is_empty();
                // The setting is the last thing that a `fetch` does.
                assert!(
                    arguments[0] == "share" || is_enabled == (at == calls),
                    "{place}"
                );
                enabled_nothing += usize::from(!is_enabled);
                said += 1;
            } else {
                assert_eq!(ran.status, 0, "{place}");
            }
        }
        assert!(said > 3, "{arguments:?}: {said} of {calls}");
        assert!(enabled_nothing > 0, "{arguments:?}: {said} of {calls}");
    }
}

// REQ-INST-004, REQ-SYNC-007: no other remote is asked for a register that went, and the one that was named is not enabled.
#[test]
fn the_other_remotes_are_not_asked_any_more() {
    let shared = Shared::new();
    shared.begin(&[(FETCH, "true"), ("register.other.fetch", "true")]);
    let mut machine = Disturbed::new(&shared.fixture.code);
    machine.busy = 1;
    let code = shared.fixture.code.clone();
    machine.instead_of_pause = Some(Box::new(move || {
        real(&code).remove_register().unwrap();
    }));
    assert_eq!(run_on(&["fetch"], &mut machine), none_is_there());
    let looks = machine.git.iter().filter(|git| git.contains("ls-remote"));
    assert_eq!(looks.count(), 1, "{:?}", machine.git);
    // The register went while this one waited, and Git was not started again for anything.
    assert_eq!(machine.git_before_lock, [machine.git.len()]);
}

// REQ-STORE-007, REQ-INST-004: a `fetch` waits for the lock while the register goes and the Git of a drain makes its
// directory again. It asks no more, because asking makes the file.
#[test]
fn a_waiting_fetch_makes_no_lock_where_git_left_something() {
    let shared = Shared::new();
    shared.begin(&[]);
    let fixture = &shared.fixture;
    let mut machine = Disturbed::new(&fixture.code);
    machine.busy = 1;
    let (code, store) = (fixture.code.clone(), fixture.store());
    machine.instead_of_pause = Some(Box::new(move || {
        real(&code).remove_register().unwrap();
        fs::create_dir_all(format!("{store}/objects/pack")).unwrap();
    }));
    assert_eq!(run_on(&["fetch", "origin"], &mut machine), none_is_there());
    assert_eq!((machine.pauses, machine.locked), (1, 1));
    assert_eq!(shared.own_files(), 0);
    assert_eq!(shared.settings(), [""; 0]);
}
