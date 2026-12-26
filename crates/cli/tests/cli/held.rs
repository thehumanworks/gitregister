//! A script that a test puts in the place of a program, that stops until the test lets it go on, and that does not outlive
//! the test.

use std::cell::RefCell;
use std::fs;
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc::channel;
use std::time::Duration;

use crate::TempDir;
use crate::install::World;
use crate::install::drained::wait_until;
use crate::install::machine::hold_git;
use crate::running::{Running, not_reaped, signal, wait_for_end};

/// How often a script looks for its file, 50 milliseconds apart: for the two minutes that a test waits for something, and
/// longer on a busy machine.
const LOOKS: u32 = 2_400;

/// The lines of a script that wait for a file at `go`. First they write down the program that called the script, and the
/// script. Without the file they end the script with a failure: when `dir`, the directory of the test, is gone, and in any
/// case after this many looks. Then they make the file, because one program can call such a script many times.
fn lines(go: &str, dir: &str, looks: u32) -> String {
    format!(
        "echo \"$PPID $$\" >>'{go}.held'; n=0; while [ ! -e '{go}' ]; do [ -d '{dir}' ] || exit 1; [ $n -lt {looks} ] || {{ : >'{go}'; exit 1; }}; sleep 0.05; n=$((n + 1)); done"
    )
}

/// The place where such scripts stop. If the test ends before it let them go on, each is ended together with the program
/// that called it, which can be a drain that no test knows. A test declares this after its directory, so that it happens
/// before that goes.
pub struct Held {
    go: String,
    dir: String,
}

impl Held {
    pub fn new(dir: &TempDir, name: &str) -> Held {
        let go = dir.at(name);
        let dir = dir.path().to_str().unwrap().to_string();
        Held { go, dir }
    }

    /// The lines of a script that stop there.
    pub fn lines(&self) -> String {
        lines(&self.go, &self.dir, LOOKS)
    }

    /// Waits until a script has stopped.
    pub fn wait(&self, what: &str) {
        wait_until(what, || !self.processes().is_empty());
    }

    /// Lets the scripts go on, and every later one.
    pub fn release(&self) {
        fs::write(&self.go, "").unwrap();
    }

    /// Each script that stopped, after the program that called it.
    pub fn processes(&self) -> Vec<[String; 2]> {
        let held = fs::read_to_string(format!("{}.held", self.go)).unwrap_or_default();
        let pairs = held.lines().filter_map(|line| line.split_once(' '));
        pairs
            .map(|(program, script)| [program, script].map(str::to_string))
            .collect()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if fs::exists(&self.go).unwrap_or(true) {
            return;
        }
        for processes in self.processes() {
            // As long as the script is there, so is the program, which waits for it.
            if signal("0", &processes[1]) {
                processes.iter().for_each(|process| {
                    signal("KILL", process);
                });
                processes.iter().for_each(|process| wait_for_end(process));
            }
        }
    }
}

/// Calls a function when it goes.
struct AtEnd<F: FnMut()>(F);

impl<F: FnMut()> Drop for AtEnd<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Runs a test that panics while a script is held, and sees that both programs are ended while the directory is still
/// there. A script that is not ended does it by itself, but only when the directory is gone. `start` starts what calls Git.
fn leaves_nothing(pattern: &str, start: fn(&World) -> Option<Running>) {
    let (sender, receiver) = channel();
    let ended = std::panic::catch_unwind(move || {
        let mut world = World::new();
        world.ok(&["init", "--no-agents"]);
        let dir = world.dir.path().to_path_buf();
        let processes = Rc::new(RefCell::new(Vec::<[String; 2]>::new()));
        // Declared here it goes after the two that end the programs, and before the world.
        let known = processes.clone();
        let _look = AtEnd(move || {
            let known = known.borrow().concat();
            let left = known.iter().filter(|process| signal("0", process));
            let seen = (known.len(), left.count(), dir.is_dir());
            let _ = sender.send((seen, not_reaped(&known)));
        });
        let held = hold_git(&mut world, "$*", pattern);
        let _running = start(&world);
        held.wait("the call");
        *processes.borrow_mut() = held.processes();
        let all = processes.borrow().concat();
        assert!(all.iter().all(|process| signal("0", process)));
        panic!("before the release");
    });
    let message = *ended.unwrap_err().downcast::<&str>().unwrap();
    assert_eq!(message, "before the release");
    let (seen, not_reaped) = receiver.recv().unwrap();
    assert_eq!(seen, (2, 0, true), "left behind{not_reaped}");
}

// REQ-CAPTURE-009: a program that a test started, and a drain in the background that a hook started.
#[test]
fn a_test_that_panics_leaves_no_program_behind() {
    leaves_nothing("*get-regexp*", |world| {
        let mut command = world.command(&world.program(), &["uninstall"]);
        Some(Running::start(&mut command))
    });
    leaves_nothing("*fast-import*", |world| {
        world.ok(&["init"]);
        world.says("Stop");
        None
    });
}

// REQ-CAPTURE-009: a test program that is killed takes nothing away. The scripts end by themselves then.
#[test]
fn a_script_that_waits_ends_by_itself() {
    let shell = |script: &str| {
        let mut command = Command::new("/bin/sh");
        command.envs([crate::support::ceiling()]);
        command.args(["-c", script]);
        command
    };
    let dir = TempDir::new();
    // After as many looks as it was given, and the next one does not wait.
    let script = lines(&dir.at("go"), dir.path().to_str().unwrap(), 3);
    for status in [1, 0] {
        assert_eq!(shell(&script).status().unwrap().code(), Some(status));
    }
    // When the directory of the test goes.
    let below = dir.at("below");
    fs::create_dir(&below).unwrap();
    let script = lines(&dir.at("other"), &below, u32::MAX);
    let mut running = Running::start(&mut shell(&script));
    std::thread::sleep(Duration::from_millis(200));
    assert!(running.try_wait().unwrap().is_none());
    fs::remove_dir(&below).unwrap();
    wait_until("the script", || running.try_wait().unwrap().is_some());
    assert_eq!(running.wait().unwrap().code(), Some(1));
}
