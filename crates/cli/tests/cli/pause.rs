//! `pause` and `resume`.

use std::fs;
use std::time::{Duration, Instant};

use register_host::Host;

use crate::disturbed::Disturbed;
use crate::install::World;
use crate::{Fixture, real, run_on, take};

// REQ-PRIV-004: no hook leaves anything while it is paused, and each command says what is now the case.
#[test]
fn nothing_is_recorded_while_it_is_paused() {
    let world = World::new();
    world.ok(&["init"]);
    let _queue = world.hold_queue();
    let commit = ["commit", "-q", "--allow-empty", "-m", "x"];
    let kinds = || {
        world.git(&commit);
        world.take().kinds
    };
    assert_eq!(kinds(), ["commit"]);
    let out = world.ok(&["resume"]);
    assert_eq!(out, "Capture is on. It was not paused.\n");
    let out = world.ok(&["pause"]);
    assert!(out.starts_with("Capture is paused: "), "{out}");
    assert!(out.contains("'gitregister resume'"), "{out}");
    assert_eq!(kinds(), [""; 0]);
    let out = world.ok(&["pause"]);
    assert!(out.starts_with("Capture is paused already."), "{out}");
    assert!(world.ok(&["status"]).contains("capture       paused; "));
    assert_eq!(kinds(), [""; 0]);
    let out = world.ok(&["resume"]);
    assert!(out.starts_with("Capture is on again, "), "{out}");
    let end = "What happened while it was paused was not noted; 'gitregister scan' finds the sessions and commits of that time.\n";
    assert!(out.ends_with(end), "{out}");
    assert!(world.ok(&["status"]).contains("capture       on; "));
    assert_eq!(kinds(), ["commit"]);
}

// REQ-CAPTURE-007: whoever reads the help first learns too how to get the time of the pause back.
#[test]
fn the_help_of_resume_names_what_finds_the_time_of_the_pause() {
    let world = World::new();
    let help = world.ok(&["help", "resume"]);
    let words: Vec<&str> = help.split_whitespace().collect();
    let end = "was not noted; 'gitregister scan' finds the sessions and commits of that time.";
    assert!(words.join(" ").contains(end), "{help}");
}

// REQ-PRIV-004: events that wait keep waiting, and without a register there is nothing to pause.
#[test]
fn what_waits_stays_and_a_register_is_needed() {
    let world = World::new();
    for command in ["pause", "resume"] {
        let ran = world.run(&[command]);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert!(ran.err.contains("Run 'gitregister init'."), "{}", ran.err);
        assert!(!fs::exists(world.register()).unwrap());
    }
    world.ok(&["init"]);
    let _queue = world.hold_queue();
    world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    world.ok(&["pause"]);
    assert_eq!(world.take().kinds, ["commit"]);
}

// ARCHITECTURE section 7.2: not through a link.
#[test]
fn a_state_directory_that_is_a_link_is_refused() {
    let fixture = Fixture::with_store("sha1");
    let elsewhere = fixture.dir.at("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, format!("{}/state", fixture.register())).unwrap();
    for arguments in [
        &["pause"][..],
        &["resume"],
        &["private", "codex:1"],
        &["uninstall", "--delete-data"],
    ] {
        assert!(fixture.refused(arguments).contains("is a symbolic link"));
    }
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

// REQ-PRIV-004, ARCHITECTURE section 5.9: somebody deletes the register at any moment of the command. It says what it says
// without one, and does not make the directory again.
#[test]
fn a_register_that_goes_meanwhile_is_not_made_again() {
    for command in ["pause", "resume"] {
        let without = Fixture::new("sha1").run(&[command]);
        assert_eq!((without.status, without.out.as_str()), (2, ""));
        // At 0 nobody comes, which tells how many calls there are.
        let mut calls = 0;
        for at in 0.. {
            if at > calls {
                break;
            }
            let fixture = Fixture::with_store("sha1");
            if command == "resume" {
                fixture.ok(&["pause"]);
            }
            let register = fixture.register();
            let mut machine = Disturbed::new(&fixture.code);
            machine.starts = true;
            let gone = register.clone();
            let go = Box::new(move || fs::remove_dir_all(&gone).unwrap());
            machine.before_call = Some((at, go));
            let ran = run_on(&[command], &mut machine);
            if at == 0 {
                assert_eq!(ran.status, 0, "{ran:?}");
                calls = machine.calls;
                continue;
            }
            assert_eq!(ran, without, "{command} {at}");
            assert!(!fs::exists(&register).unwrap(), "{command} {at}");
        }
        assert!(calls > 3);
    }
}

const MAY_RUN: &str = "A drain may still be finishing one capture";

// REQ-PRIV-004: `pause` returns when no drain is within a capture any more. Somebody else has the lock here for that drain.
#[test]
fn a_pause_waits_for_the_drain_that_runs() {
    let fixture = Fixture::with_store("sha1");
    let lock = format!("{}/lock", fixture.register());
    let paused = format!("{}/state/paused", fixture.register());
    for begins in ["Capture is paused: ", "Capture is paused already."] {
        let mut drain = real(&fixture.code);
        take(&mut drain, &lock);
        let code = fixture.code.clone();
        let pause = std::thread::spawn(move || run_on(&["pause"], real(&code)));
        let start = Instant::now();
        while !fs::exists(&paused).unwrap() {
            assert!(start.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(200));
        assert!(!pause.is_finished());
        drain.unlock(&lock).unwrap();
        let ran = pause.join().unwrap();
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert!(
            ran.out.starts_with(begins) && !ran.out.contains(MAY_RUN),
            "{}",
            ran.out
        );
    }
    // It gives the lock back itself, and not only by its end: its machine is still there.
    let mut machine = Disturbed::new(&fixture.code);
    assert_eq!(run_on(&["pause"], &mut machine).status, 0);
    assert_eq!(machine.locked, 1);
    take(&mut real(&fixture.code), &lock);
    drop(machine);
}

// REQ-PRIV-004: it does not wait for ever, and says then what it does not know. Without locks a drain is known by its file.
#[test]
fn a_pause_says_that_a_drain_may_still_run() {
    let fixture = Fixture::with_store("sha1");
    let paused = format!("{}/state/paused", fixture.register());
    let drains = format!("{}/state/drains", fixture.register());
    let pause = |busy: usize, without_locks: bool| {
        let mut machine = Disturbed::new(&fixture.code);
        (machine.busy, machine.without_locks) = (busy, without_locks);
        let _ = fs::remove_file(&paused);
        let ran = run_on(&["pause"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert!(ran.out.starts_with("Capture is paused: "), "{}", ran.out);
        assert!(fs::exists(&paused).unwrap());
        let warning = if without_locks {
            "A drain or another gitregister command may still be finishing one capture"
        } else {
            MAY_RUN
        };
        (ran.out.contains(warning), machine.pauses)
    };
    assert_eq!(pause(usize::MAX, false), (true, 199));
    assert_eq!(pause(3, false), (false, 3));
    assert_eq!(pause(0, true), (false, 0));
    let now = Disturbed::new(&fixture.code).now;
    crate::write(&format!("{drains}/{now:020}-0011223344556677"), b"");
    assert_eq!(pause(0, true), (true, 199));
}
