//! Drains and hooks at the same time (REQ-STORE-007, REQ-CAPTURE-009).

use std::cell::RefCell;
use std::fs::{File, TryLockError};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

use register_cli::drain::{Purpose, Stopped, drain};

use super::{CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, claude, codex, name};
use crate::binary::PROGRAM;
use crate::disturbed::Disturbed;
use crate::install::World;
use crate::install::drained::wait_until;
use crate::running::Running;
use crate::{Fixture, git};

fn start(fixture: &Fixture) -> Running {
    let mut command = Command::new(PROGRAM);
    command
        .arg("drain")
        .current_dir(&fixture.code)
        .env_clear()
        .envs([crate::support::ceiling()])
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", crate::home_of(&fixture.code))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Running::start(&mut command)
}

// REQ-NFR-004, REQ-CAPTURE-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.1): a hook does not wait for the lock. This test has it while
// an agent's hook and then a hook of Git run, and gives it back only when they have returned. The drains that they started are
// what does the work then: nobody starts another one. A hook that waited itself would return after its drain gave up, and the
// events would stay.
// model: Drain.AHookNeverWaits
#[test]
fn a_hook_returns_while_somebody_has_the_lock() {
    let world = World::new();
    world.ok(&["init"]);
    let store = format!("{}/store.git", world.register());
    let sessions = || git(&store, &["for-each-ref", "refs/register/sessions"]);
    let hooks: [&dyn Fn(); 2] = [&|| world.says("SessionEnd"), &|| {
        world.git(&["commit", "-q", "--allow-empty", "-m", "second"]);
    }];
    for hook in hooks {
        let before = sessions();
        let held = world.hold_queue();
        hook();
        let other = File::open(format!("{}/lock", world.register())).unwrap();
        assert!(matches!(other.try_lock(), Err(TryLockError::WouldBlock)));
        assert_eq!((world.waiting(), sessions()), (1, before));
        drop(held);
        wait_until("the drain of the hook", || world.waiting() == 0);
        assert_eq!(sessions().lines().count(), 1);
    }
}

// REQ-STORE-007: the second drain begins while the first one holds the lock.
// model: Drain.OneWriter
#[test]
fn of_two_drains_one_does_the_work() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    let second: Rc<RefCell<Option<Running>>> = Rc::default();
    let mut first = Disturbed::new(&fixture.code);
    let (of, started) = (Rc::clone(&fixture), Rc::clone(&second));
    first.meanwhile = Some(Box::new(move || {
        let mut started = started.borrow_mut();
        started.get_or_insert_with(|| start(&of));
        // Time to come as far as the lock.
        std::thread::sleep(Duration::from_millis(300));
    }));
    fixture.drain_with(&mut first);
    let refs = fixture.refs();
    drop(first);
    let second = second.borrow_mut().take().unwrap();
    let output = Child::from(second).wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!((output.stdout.len(), output.stderr.len()), (0, 0));
    assert_eq!(fixture.refs(), refs);
    assert_eq!(fixture.stored(&session), [CLAUDE]);
    assert_eq!((fixture.queued().len(), fixture.log()), (0, String::new()));
}

// REQ-STORE-007, REQ-CAPTURE-008: a drain does not wait for ever, and says nothing about it. A command that drains first
// gets to know why it did not.
#[test]
fn a_drain_that_finds_the_lock_busy_ends_quietly() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let before = fixture.everything();
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    machine.busy = usize::MAX;
    fixture.drain_with(&mut machine);
    assert_eq!((machine.locked, machine.pauses), (200, 199));
    assert_eq!(fixture.everything(), before);

    let layout = fixture.layout();
    let stopped = drain(&mut &mut machine, &layout, Purpose::Answer);
    assert!(matches!(stopped, Err(Stopped::Busy)));
}

// REQ-CAPTURE-009: a hook that writes an event while the last round is under way starts a drain that may find the lock
// busy. So the one that has the lock looks once more.
#[test]
fn an_event_that_comes_during_the_last_round_is_handled() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    let late = fixture.place("c/s.jsonl", CODEX);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    let of = Rc::clone(&fixture);
    let mut is_written = false;
    machine.meanwhile = Some(Box::new(move || {
        if !is_written {
            of.stop(2, &codex(CODEX_ID), &late);
            is_written = true;
        }
    }));
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.stored(&codex(CODEX_ID)), [CODEX]);
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-STORE-007: an event that cannot be removed stays, and the drain ends all the same.
#[test]
fn an_event_that_cannot_be_deleted_does_not_keep_the_drain_going() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    machine.keeps = Some("/events/");
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.queued(), [name(1)]);
    assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
    fixture.drain();
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-CAPTURE-008: a link that leads nowhere is listed each time and never there.
#[test]
fn a_link_that_leads_nowhere_does_not_keep_the_drain_going() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    let link = format!("{}/events/{}", fixture.register(), name(2));
    std::os::unix::fs::symlink(fixture.dir.at("nowhere"), link).unwrap();
    fixture.drain_with(&mut Disturbed::new(&fixture.code));
    assert_eq!(fixture.stored(&session).len(), 1);
    assert_eq!(fixture.queued(), [name(2)]);
}
